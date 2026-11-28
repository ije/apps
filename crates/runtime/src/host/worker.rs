use super::{
  Host, WORKER_PAGE,
  context::{JsContext, NEXT},
};
use crate::{
  dom::Document,
  jsc::{JavaScriptCore, Role, payload::Payload},
  web::worker::Job,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
  cell::RefCell,
  rc::Rc,
  sync::{atomic::Ordering, mpsc},
};

// Runs the script of a worker in a new JavaScript context, on the worker thread.
pub(crate) fn run(mut job: Job) -> Result<()> {
  let host = Rc::new(RefCell::new(Host::new(std::mem::take(&mut job.app))));
  let role = if job.native {
    Role::Main
  } else {
    host.borrow().store.borrow_mut().pages.insert(
      WORKER_PAGE,
      crate::render::Page {
        doc: Document::parse("<html><body></body></html>"),
        dirty: false,
        ..Default::default()
      },
    );
    Role::Renderer(WORKER_PAGE)
  };
  let api = JavaScriptCore::load()?;
  let engine = JsContext::new_interruptible(api.clone(), host, role, Some(job.stop.clone()))?;
  // Declared after the engine, so it is cleared before the VM goes away.
  struct Clear(crate::web::worker::Running);
  impl Drop for Clear {
    fn drop(&mut self) {
      self
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    }
  }
  *job
    .running
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(api.terminator());
  let _clear = Clear(job.running.clone());
  engine.eval("for (const name of ['document', 'window', 'screen', 'screenX', 'screenY', 'screenLeft', 'screenTop', 'outerWidth', 'outerHeight', 'localStorage', 'sessionStorage']) delete globalThis[name]; globalThis.self=globalThis;", "apps:worker-scope")?;
  if job.native {
    engine.eval(
      "globalThis.require = globalThis.__apps.module.createRequire(); globalThis.onmessage = null;",
      "apps:worker-modules",
    )?;
  }
  job.online();
  engine.eval_page(std::str::from_utf8(&job.source)?, &job.url)?;
  while engine.eval_page(NEXT, &job.url)? == "true" {}
  while !job.stop.load(Ordering::Acquire) {
    let mut delay = engine.tick()?;
    if job.ends && delay != 0 {
      if !api.run_deferred() && engine.call("__appsAlive", &[])? != "true" {
        break;
      }
      // The deferred work above can queue timers.
      delay = engine
        .call("__appsDelay", &[])?
        .parse::<f64>()
        .map_or(-1, |next| next.ceil() as i64);
    }
    crate::jsc::idle(true);
    let wait = api.wait(delay);
    let message = match wait {
      Some(wait) => job.inbox.recv_timeout(wait),
      None => job
        .inbox
        .recv()
        .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
    };
    if api.shrink_due() {
      api.shrink();
      #[cfg(target_os = "macos")]
      crate::malloc::flush();
    }
    crate::jsc::idle(false);
    match message {
      Ok(message) => {
        for message in std::iter::once(message).chain(job.inbox.try_iter().take(63)) {
          // A message has its text and, from a shared worker connection, its port. A port alone connects.
          let port = message.value[1].as_u64().unwrap_or(0);
          match &message.value[0] {
            // The text goes to JavaScript as a string with one copy, and the buffers as an array after it.
            Value::String(_) => {
              let Payload { mut value, buffers } = message;
              if let Some(items) = value.as_array_mut() {
                items.resize(2, Value::Null);
                items.push(
                  (0..buffers.len())
                    .map(|index| json!({"$appsBytes": index}))
                    .collect(),
                );
              }
              engine.deliver("__appsWorkerReceive", Payload { value, buffers })?;
            }
            Value::Number(port) => {
              engine.call("__appsWorkerConnect", &[&port.to_string()])?;
            }
            Value::Null if message.value[1].is_u64() => {
              engine.call("__appsWorkerDisconnect", &[&port.to_string()])?;
            }
            _ => {}
          }
        }
      }
      Err(mpsc::RecvTimeoutError::Timeout) => {}
      Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
    }
  }
  Ok(())
}
