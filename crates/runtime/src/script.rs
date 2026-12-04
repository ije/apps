use crate::{bundle::Bundle, host::Host, host::context::JsContext, jsc::JavaScriptCore, jsc::Role};
use anyhow::{Context, Result};
use std::{cell::RefCell, rc::Rc, sync::mpsc};

pub fn run(mut bundle: Bundle, argv: Vec<String>) -> Result<i32> {
  let script = argv
    .get(1)
    .context("Usage: ELECTRON_RUN_AS_NODE=1 <app> <script> [arguments]")?;
  let name = script.strip_prefix("apps:///").unwrap_or(script);
  let source = match bundle.scripts.remove(name) {
    Some(source) => source,
    None => bundle
      .files
      .remove(name)
      .with_context(|| format!("Cannot find the script {script}"))?
      .into(),
  };
  drop(bundle.files.remove("app.js"));
  let (wake, wakes) = mpsc::channel();
  crate::jsc::Waker::install(move || {
    let _ = wake.send(());
  });
  let package =
    crate::bundle::Package::parse(bundle.files.get("package.json").map(String::as_str))?;
  let host = Rc::new(RefCell::new(Host {
    argv: Some(argv),
    ..Host::new(crate::bundle::AppInfo::new(&mut bundle, &package, false)?)
  }));
  let engine = JsContext::new(JavaScriptCore::load()?, host, Role::Main)?;
  engine.eval(
    "globalThis.require = globalThis.__apps.module.createRequire();",
    "apps:node",
  )?;
  engine.eval_page(std::str::from_utf8(&source)?, "apps:node")?;
  while engine.eval_page(crate::host::context::NEXT, "apps:node")? == "true" {}
  let code = engine.run_idle(
    true,
    true,
    |wait| {
      match wait {
        Some(wait) => drop(wakes.recv_timeout(wait)),
        None => drop(wakes.recv()),
      }
      while wakes.try_recv().is_ok() {}
    },
    |()| Ok(true),
  )?;
  std::mem::forget(engine);
  Ok(code)
}
