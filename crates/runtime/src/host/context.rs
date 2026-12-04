use crate::{
  host::Host,
  jsc::{
    self, Callback, JavaScriptCore, Ptr, Role,
    context::{Context as Engine, Runtime, runtime_sources},
    encoding, inspector_connect, inspector_disconnect, inspector_dispatch, payload, script_source,
  },
};
use anyhow::{Context, Result, bail};
use bbtree::unsync::BBTreeMap;
use std::{cell::RefCell, collections::HashMap, ptr, rc::Rc};

pub(super) struct Binding {
  pub(super) api: Rc<JavaScriptCore>,
  pub(super) host: Rc<RefCell<Host>>,
  pub(super) role: Role,
  pub(super) sqlite: RefCell<crate::node::sqlite::State>,
  pub(super) web: RefCell<crate::web::State>,
  pub(super) ffi: crate::node::ffi::State,
  pub(super) node: RefCell<crate::node::State>,
  pub(super) inspector: std::cell::Cell<Ptr>,
  internal: Ptr,
  hooks: RefCell<HashMap<&'static str, Ptr>>,
}

impl Binding {
  // Finds a function of the internal object once, and keeps it protected until the context closes.
  pub(super) fn hook(&self, ctx: Ptr, name: &'static str) -> Result<Ptr> {
    if let Some(&function) = self.hooks.borrow().get(name) {
      return Ok(function);
    }
    let api = &self.api;
    let key = api.string(name);
    let mut exception = ptr::null_mut();
    let function = unsafe { (api.get)(ctx, self.internal, key, &mut exception) };
    unsafe { (api.string_release)(key) };
    // JSC casts call targets to objects without checking, so a primitive would crash.
    anyhow::ensure!(
      exception.is_null()
        && unsafe { (api.value_type)(ctx, function) } == 5
        && unsafe { (api.is_function)(ctx, function) },
      "Missing JavaScript function: {name}"
    );
    unsafe { (api.protect)(ctx, function) };
    self.hooks.borrow_mut().insert(name, function);
    Ok(function)
  }
}

#[cfg(debug_assertions)]
thread_local! {
  static HOOKS_EXPOSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Debug builds only: page realms that this thread makes after this call keep their hooks on the global object, for
// tests that call them from page code. `APPS_EXPOSE_HOOKS=1` does the same for a whole debug runtime.
#[cfg(debug_assertions)]
pub fn expose_hooks() {
  HOOKS_EXPOSED.set(true);
}

// The binding of a context of this thread.
pub(super) fn binding(ctx: Ptr) -> Option<Rc<Binding>> {
  jsc::data(ctx)
}

thread_local! {
    static ARMED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // The render loop sets this, so engines without windows, like the CLI's, don't link the renderer.
    pub(crate) static REFLOW: std::cell::Cell<Option<fn(u64)>> = const { std::cell::Cell::new(None) };
    pub(crate) static CLIPBOARD: std::cell::Cell<Option<Clipboard>> = const { std::cell::Cell::new(None) };
    // The render thread sets this, because only the main thread can make native calls.
    pub(crate) static NATIVE: std::cell::Cell<Option<NativeCall>> = const { std::cell::Cell::new(None) };
    // The render thread must stop before statics go, so the main thread sets this.
    pub(crate) static BEFORE_EXIT: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

type Clipboard = fn(Option<String>) -> Option<String>;
type NativeCall = fn(&str, &serde_json::Value) -> Result<serde_json::Value>;

pub(crate) fn contexts() -> Vec<(usize, Role)> {
  jsc::contexts::<Binding>()
    .into_iter()
    .map(|(ctx, binding)| (ctx as usize, binding.role))
    .collect()
}

pub(crate) fn connect_inspector(ctx: usize) -> Result<bool> {
  let binding = binding(ctx as Ptr).context("The JavaScript context is closed")?;
  if !binding.inspector.get().is_null() {
    return Ok(false);
  }
  binding.inspector.set(inspector_connect(ctx)?);
  Ok(true)
}

pub(crate) fn inspect(ctx: usize, message: &str) -> Result<()> {
  connect_inspector(ctx)?;
  inspector_dispatch(ctx, message)
}

unsafe extern "C" fn compile(
  ctx: Ptr,
  _function: Ptr,
  _this: Ptr,
  count: usize,
  args: *const Ptr,
  exception: *mut Ptr,
) -> Ptr {
  let Some(binding) = binding(ctx) else {
    return ptr::null_mut();
  };
  let api = &binding.api;
  // Without jsExecute, pages compile only while Rust evaluates one of their own scripts, never from later strings.
  if matches!(binding.role, Role::Renderer(_))
    && ARMED.get() != ctx as usize
    && !binding
      .host
      .try_borrow()
      .is_ok_and(|host| host.app.features.has(crate::bundle::Feature::JsExecute))
  {
    api.throw(
      ctx,
      exception,
      "EvalError: Code generation is disabled in pages",
    );
    return ptr::null_mut();
  }
  let args = if count == 0 || args.is_null() {
    &[][..]
  } else {
    unsafe { std::slice::from_raw_parts(args, count) }
  };
  api.compile(ctx, args, exception)
}

// This runs only scripts of the app bundle, by name, and never arms code generation.
unsafe extern "C" fn chunk(
  ctx: Ptr,
  _function: Ptr,
  _this: Ptr,
  count: usize,
  args: *const Ptr,
  exception: *mut Ptr,
) -> Ptr {
  let Some(binding) = binding(ctx) else {
    return ptr::null_mut();
  };
  let api = &binding.api;
  let name = if count == 1 {
    api.text(ctx, unsafe { *args })
  } else {
    String::new()
  };
  let source = binding
    .host
    .try_borrow()
    .ok()
    .and_then(|host| host.app.scripts.get(&name).cloned());
  match source.filter(|source| source.is_ascii() || std::str::from_utf8(source).is_ok()) {
    Some(source) => api.run_chunk(ctx, &name, source, exception),
    None => {
      api.throw(
        ctx,
        exception,
        &format!("Error: Missing bundled script: {name}"),
      );
      ptr::null_mut()
    }
  }
}

unsafe extern "C" fn ffi_call(
  ctx: Ptr,
  _function: Ptr,
  _this: Ptr,
  count: usize,
  args: *const Ptr,
  exception: *mut Ptr,
) -> Ptr {
  let Some(binding) = binding(ctx) else {
    return ptr::null_mut();
  };
  let (api, role, ffi) = (&binding.api, binding.role, &binding.ffi);
  let result = (|| -> Result<crate::node::ffi::Output> {
    anyhow::ensure!(count > 0 && !args.is_null(), "Missing FFI request");
    let values = unsafe { std::slice::from_raw_parts(args, count) };
    if api.kind(ctx, values[0]) == 3 {
      let id = api.to_f64(ctx, values[0]) as u64;
      return ffi
        .invoke(api, ctx, role, id, &values[1..])
        .map(crate::node::ffi::Output::Object);
    }
    let request = serde_json::from_str(&api.text(ctx, values[0]))?;
    ffi.call(api, ctx, role, &request, &values[1..])
  })();
  let value = match result {
    Ok(crate::node::ffi::Output::Object(value)) => return value,
    Ok(crate::node::ffi::Output::Json(value)) => serde_json::json!({"value":value}),
    Err(error) => serde_json::json!({"error":error.to_string()}),
  };
  if !exception.is_null() {
    unsafe { *exception = ptr::null_mut() };
  }
  api.make_text(ctx, &value.to_string())
}

unsafe extern "C" fn page_limit(ctx: Ptr, _: Ptr) -> bool {
  let Some(binding) = binding(ctx) else {
    return false;
  };
  let (api, role) = (&binding.api, binding.role);
  let (Role::Renderer(id) | Role::Preload(id)) = role else {
    return false;
  };
  // The limit ends with this call, so a script that goes on needs a new one.
  let again = || {
    api.limit_pages(page_limit);
    false
  };
  if stopping(id) {
    return true;
  }
  if !matches!(role, Role::Renderer(_)) {
    return again();
  }
  if api.over_limit() {
    return true;
  }
  again()
}

static STOPPING: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
static STOP_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn stopping(id: u64) -> bool {
  STOP_ALL.load(std::sync::atomic::Ordering::Acquire)
    || STOPPING
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner)
      .contains(&id)
}

pub(crate) fn stop_page(id: u64) {
  STOPPING
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
    .push(id);
}

pub(crate) fn page_stopped(id: u64) {
  STOPPING
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
    .retain(|&other| other != id);
}

pub(crate) fn stop_pages() {
  STOP_ALL.store(true, std::sync::atomic::Ordering::Release);
}

struct Interrupt {
  stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
  api: Rc<JavaScriptCore>,
}

// Bundles run one entry script per call of this source, so callers loop until it returns `false`.
pub(crate) const NEXT: &str = "this.__appsNext?.()";

pub struct JsContext {
  engine: Engine,
  binding: Rc<Binding>,
  napi: Option<Rc<crate::node::napi::Root>>,
  // Kept for the limit callback, which reads it.
  _interrupt: Option<Box<Interrupt>>,
}

impl JsContext {
  pub fn new(api: Rc<JavaScriptCore>, host: Rc<RefCell<Host>>, role: Role) -> Result<Self> {
    Self::new_interruptible(api, host, role, None)
  }

  pub fn new_interruptible(
    api: Rc<JavaScriptCore>,
    host: Rc<RefCell<Host>>,
    role: Role,
    interrupt: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
  ) -> Result<Self> {
    let devtools = !host.borrow().app.packaged;
    let mut engine = Engine::new(api.clone(), &format!("apps {role:?}"), devtools)?;
    #[cfg(debug_assertions)]
    let exposed = HOOKS_EXPOSED.get() || std::env::var_os("APPS_EXPOSE_HOOKS").is_some();
    #[cfg(not(debug_assertions))]
    let exposed = false;
    engine.add_internal(matches!(role, Role::Renderer(_)) && !exposed);
    let ctx = engine.ptr();
    let binding = Binding {
      api: api.clone(),
      host: host.clone(),
      role,
      sqlite: RefCell::default(),
      web: RefCell::new(crate::web::State::new(
        role,
        host.borrow().app.assets.clone(),
        super::worker::run,
      )),
      ffi: Default::default(),
      node: RefCell::default(),
      inspector: std::cell::Cell::new(ptr::null_mut()),
      internal: engine.internal(),
      hooks: RefCell::default(),
    };
    let callback_api = api.clone();
    binding
      .sqlite
      .borrow_mut()
      .set_authorizer_callback(Rc::new(move |id, action, args| {
        let name = "__appsSqliteAuthorize";
        let function = self::binding(ctx)
          .context("The JavaScript context is closed")?
          .hook(ctx, name)?;
        callback_api
          .call_json(
            ctx,
            function,
            name,
            &[
              &id.to_string(),
              &action.to_string(),
              &serde_json::to_string(&args)?,
            ],
            |value| callback_api.text(ctx, value),
          )?
          .parse::<i32>()
          .context("Authorizer must return a SQLite authorization code")
      }));
    binding.web.borrow_mut().configure_storage(
      &host.borrow().app,
      match role {
        Role::Renderer(id) | Role::Preload(id) => Some(id),
        Role::Main => None,
      },
    );
    let binding = Rc::new(binding);
    jsc::register(ctx, api.clone(), binding.clone());
    let napi = role
      .has_node_apis()
      .then(|| crate::node::napi::Root::new(api.clone(), ctx, &host.borrow().store));
    let interrupt = match interrupt {
      Some(stop) => {
        unsafe extern "C" fn interrupted(_: Ptr, context: Ptr) -> bool {
          let state = unsafe { &*context.cast::<Interrupt>() };
          if state.stop.load(std::sync::atomic::Ordering::Acquire) {
            return true;
          }
          state.api.limit(0.01, interrupted, context);
          false
        }
        let mut state = Box::new(Interrupt {
          stop,
          api: api.clone(),
        });
        api.limit(0.01, interrupted, (&mut *state as *mut Interrupt).cast());
        Some(state)
      }
      None => {
        if matches!(role, Role::Renderer(_)) {
          // The limit is per context group, which every engine of this thread shares.
          api.limit_pages(page_limit);
        }
        None
      }
    };
    encoding::install(
      &api,
      ctx,
      &[
        ("digest", crate::node::system::digest),
        ("url", crate::web::url_parts),
      ],
    );
    let natives = [
      ("__appsNative", super::ops::call as Callback),
      ("__appsNow", jsc::context::now),
      ("__appsLoadAddon", crate::node::napi::load),
      ("__appsFFINative", ffi_call),
      ("__appsIsProxy", jsc::context::is_proxy),
    ];
    let count = if role.has_node_apis() {
      natives.len()
    } else {
      2
    };
    engine.install(true, &natives[..count]);
    if devtools || matches!(role, Role::Renderer(_)) {
      // Pages get the compiler only as `this` of their own scripts, see `eval_page`.
      if matches!(role, Role::Renderer(_)) {
        engine.add_scope(devtools);
      }
      engine.install(false, &[("__appsCompile", compile)]);
    }
    engine.install(false, &[("__appsChunk", chunk)]);
    let engine = Self {
      engine,
      binding,
      napi,
      _interrupt: interrupt,
    };
    // Bootstrap scripts call into the host, so the host is only borrowed per check.
    let features = host.borrow().app.features;
    let disabled: Vec<_> = crate::bundle::Feature::ALL
      .into_iter()
      .filter(|&feature| !features.has(feature))
      .map(crate::bundle::Feature::name)
      .collect();
    engine.eval(
      &format!(
        "globalThis.__appsRole=[{},{}];globalThis.__appsDisabled={};",
        serde_json::to_string(&role)?,
        role.has_node_apis(),
        serde_json::to_string(&disabled)?
      ),
      "apps:role",
    )?;
    engine.engine.api().attach_aot(ctx);
    if role.has_node_apis() {
      for (url, source) in runtime_sources(Runtime::Node) {
        engine.run(source(), url)?;
      }
    }
    for (url, source) in runtime_sources(Runtime::Web) {
      engine.run(source(), url)?;
    }
    engine.engine.take_hooks();
    if matches!(role, Role::Renderer(_)) {
      let dev = crate::bundle::DEV.load(std::sync::atomic::Ordering::Relaxed);
      if dev {
        engine.eval("globalThis.__appsInternal.__appsDev=true", "apps:dev")?;
      }
      for (url, source) in runtime_sources(Runtime::Page) {
        if *url != "apps:gpu" || features.has(crate::bundle::Feature::WebGpu) {
          engine.run(source(), url)?;
        }
      }
      if !features.has(crate::bundle::Feature::JsExecute) {
        engine
          .engine
          .disable_eval("Code generation is disabled in pages");
      }
    }
    engine.eval(
      "delete globalThis.__appsRejection;delete globalThis.__appsModuleLoader;delete globalThis.__appsInternal",
      "apps:internal",
    )?;
    Ok(engine)
  }

  pub fn eval(&self, source: &str, url: &str) -> Result<String> {
    self.evaluate(source, url, false)
  }

  fn run(&self, source: &'static str, url: &'static str) -> Result<()> {
    let mut exception = ptr::null_mut();
    let result = self.engine.run(source, url, &mut exception);
    self.checked(url, result, exception).map(drop)
  }

  fn checked(&self, url: &str, result: Ptr, exception: Ptr) -> Result<Ptr> {
    if !exception.is_null() {
      let message = self.engine.api().text(self.engine.ptr(), exception);
      self.log(url, &message);
      bail!("{message}");
    }
    anyhow::ensure!(!result.is_null(), "JSC returned no value");
    Ok(result)
  }

  pub fn eval_page(&self, source: &str, url: &str) -> Result<String> {
    struct Armed(usize);
    impl Drop for Armed {
      fn drop(&mut self) {
        ARMED.set(self.0);
      }
    }
    let _armed = Armed(ARMED.replace(self.engine.ptr() as usize));
    self.evaluate(source, url, self.engine.has_scope())
  }

  // The loop of a context without frames: it runs due tasks, then gives `wait` the time to the next timer or shrink,
  // and `handle` what `wait` got, until `handle` returns false. With `ends`, it also returns once no work is left,
  // with the exit code of `__appsFinish` when `finish`, else 0.
  pub(crate) fn run_idle<M>(
    &self,
    ends: bool,
    finish: bool,
    mut wait: impl FnMut(Option<std::time::Duration>) -> M,
    mut handle: impl FnMut(M) -> Result<bool>,
  ) -> Result<i32> {
    let api = self.engine.api();
    loop {
      let mut delay = self.tick()?;
      if ends && delay != 0 && !self.napi.as_ref().is_some_and(|napi| napi.pending()) {
        if !api.run_deferred() && self.call("__appsAlive", &[])? != "true" {
          if !finish {
            return Ok(0);
          }
          let code = self.call("__appsFinish", &[])?;
          if code != "-1" {
            return Ok(code.parse().unwrap_or(0));
          }
          continue;
        }
        // The deferred work above can queue timers.
        delay = self
          .call("__appsDelay", &[])?
          .parse::<f64>()
          .map_or(-1, |next| next.ceil() as i64);
      }
      jsc::idle(true);
      let got = wait(api.wait(delay));
      if api.shrink_due() {
        api.shrink();
        #[cfg(target_os = "macos")]
        crate::malloc::flush();
      }
      jsc::idle(false);
      if !handle(got)? {
        return Ok(0);
      }
    }
  }

  // Calls a function of the internal object with JSON arguments. Unlike a script of new text, it compiles nothing.
  pub fn call(&self, name: &'static str, arguments: &[&str]) -> Result<String> {
    self.call_read(name, arguments, |value| {
      self.engine.api().text(self.engine.ptr(), value)
    })
  }

  // Like `call`, but reads the result as JSON. `undefined` reads as `null`.
  pub fn call_value(&self, name: &'static str, arguments: &[&str]) -> Result<serde_json::Value> {
    let (api, ctx) = (self.engine.api(), self.engine.ptr());
    let text = self.call_read(name, arguments, |value| unsafe {
      let json = (api.json_string)(ctx, value, 0, ptr::null_mut());
      (!json.is_null()).then(|| {
        let text = api.text(ctx, (api.make_string)(ctx, json));
        (api.string_release)(json);
        text
      })
    })?;
    Ok(match text {
      Some(text) => serde_json::from_str(&text)?,
      None => serde_json::Value::Null,
    })
  }

  fn call_read<T>(
    &self,
    name: &'static str,
    arguments: &[&str],
    read: impl FnOnce(Ptr) -> T,
  ) -> Result<T> {
    let ctx = self.engine.ptr();
    let function = self.binding.hook(ctx, name)?;
    self
      .engine
      .api()
      .call_json(ctx, function, name, arguments, read)
  }

  fn evaluate(&self, source: &str, url: &str, scoped: bool) -> Result<String> {
    let mut exception = ptr::null_mut();
    let result = self.engine.evaluate(source, url, scoped, &mut exception)?;
    Ok(
      self
        .engine
        .api()
        .text(self.engine.ptr(), self.checked(url, result, exception)?),
    )
  }

  // Like `call`, and logs an error to the console of the page.
  pub fn call_logged(&self, name: &'static str, arguments: &[&str], url: &str) -> Result<String> {
    self
      .call(name, arguments)
      .inspect_err(|error| self.log(url, &error.to_string()))
  }

  fn log(&self, url: &str, message: &str) {
    if let Some(binding) = binding(self.engine.ptr())
      && let Ok(mut host) = binding.host.try_borrow_mut()
      && !host.app.packaged
    {
      host.log(serde_json::json!({"type":"error","message":format!("{url}: {message}")}));
    }
  }

  pub(crate) fn receive(&self, payload: payload::Payload) -> Result<payload::Payload> {
    let ctx = self.engine.ptr();
    let receiver = self.binding.hook(ctx, "__appsBridgeReceive")?;
    payload::receive(self.engine.api(), ctx, receiver, payload)
  }

  // Calls a function of the internal object with the items of a payload as its arguments.
  pub(crate) fn deliver(&self, function: &'static str, payload: payload::Payload) -> Result<()> {
    let ctx = self.engine.ptr();
    let receiver = self.binding.hook(ctx, function)?;
    payload::bridge(self.engine.api(), ctx, receiver, payload).map(|_| ())
  }

  pub(crate) fn heap(&self) -> Result<serde_json::Value> {
    self.engine.heap()
  }

  pub fn collect_garbage(&self) {
    self.engine.collect_garbage();
  }

  // Runs due tasks for one slice, or less when a frame or input waits. 0 means that tasks are left.
  pub fn tick(&self) -> Result<i64> {
    Ok(self.slice()?.unwrap_or(0))
  }

  // Runs all due tasks, for loops that wait for no frames.
  pub fn tick_all(&self) -> Result<i64> {
    loop {
      if let Some(delay) = self.slice()? {
        return Ok(delay);
      }
    }
  }

  fn slice(&self) -> Result<Option<i64>> {
    if let Some(napi) = &self.napi {
      napi.sweep();
      napi.drain();
    }
    self.engine.api().run_deferred();
    // Storage events and channel messages from other contexts are read only after a wake that brought some.
    let events = self
      .binding
      .web
      .try_borrow()
      .is_ok_and(|web| web.events.swap(false, std::sync::atomic::Ordering::AcqRel));
    let mut arguments: &[&str] = if events { &["true"] } else { &[] };
    // `__appsTick` runs tasks for about 1 ms and returns -2 when tasks are left. Eight of these make the slice.
    for _ in 0..8 {
      let delay = self
        .call_read("__appsTick", std::mem::take(&mut arguments), |value| {
          self.engine.api().to_f64(self.engine.ptr(), value)
        })
        .inspect_err(|error| self.log("apps:tick", &error.to_string()))?;
      if delay != -2. {
        // Delays can be fractional, so round up or the loop wakes before the timer is due.
        let delay = if delay.is_finite() {
          delay.ceil() as i64
        } else {
          -1
        };
        return Ok(Some(self.engine.api().next_delay(delay)));
      }
      if renderer::work_waiting() {
        break;
      }
    }
    Ok(None)
  }

  pub fn validate_bundle(&self, files: &BBTreeMap<String, String>) -> Result<()> {
    self.install(files)?;
    self.eval_page(&script_source(files, false), "apps:validate")?;
    Ok(())
  }

  pub fn load_bundle(&self, files: &BBTreeMap<String, String>, entry: &str) -> Result<()> {
    self.load_main(files, &script_source(files, true), entry)
  }

  // `source` is a main script from `script_source`. A built app keeps it in its mapped bundle.
  pub fn load_main(
    &self,
    files: &BBTreeMap<String, String>,
    source: &str,
    entry: &str,
  ) -> Result<()> {
    self.install(files)?;
    self
      .eval_page(source, entry)
      .context("Cannot execute the app bundle")?;
    while self.eval_page(NEXT, entry)? == "true" {}
    Ok(())
  }

  fn install(&self, files: &BBTreeMap<String, String>) -> Result<()> {
    {
      let binding = binding(self.engine.ptr()).context("The JavaScript context is closed")?;
      let mut host = binding.host.borrow_mut();
      host.update_app(|app| app.install(files))?;
      if !host.app.scripts.is_empty() {
        let window = match binding.role {
          Role::Renderer(id) | Role::Preload(id) => Some(id),
          Role::Main => None,
        };
        binding
          .web
          .borrow_mut()
          .configure_storage(&host.app, window);
      }
    }
    Ok(())
  }
}

impl Drop for JsContext {
  fn drop(&mut self) {
    if let Some(napi) = &self.napi {
      napi.close();
    }
    let binding = jsc::forget(self.engine.ptr()).and_then(|data| data.downcast::<Binding>().ok());
    for function in self.binding.hooks.take().into_values() {
      unsafe { (self.engine.api().unprotect)(self.engine.ptr(), function) };
    }
    if let Some(binding) = &binding {
      if let Role::Preload(id) = binding.role
        && let Ok(mut host) = binding.host.try_borrow_mut()
      {
        host.bridge.remove(&id);
      }
      // Bridge code names contexts by their text form, like `preload:1`.
      let role = serde_json::to_string(&binding.role.to_string()).unwrap();
      for (ctx, peer) in jsc::contexts::<Binding>() {
        if Rc::ptr_eq(&binding.host, &peer.host) {
          let name = "__appsBridgeClosed";
          if let Ok(function) = peer.hook(ctx, name) {
            let _ = peer.api.call_json(ctx, function, name, &[&role], drop);
          }
        }
      }
    }
    if let Some(connection) = binding
      .map(|binding| binding.inspector.get())
      .filter(|connection| !connection.is_null())
    {
      // A connected inspector keeps the global object alive.
      inspector_disconnect(self.engine.ptr(), connection);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::{
    host::ops::{access, dispatch},
    jsc::add_mapped,
  };

  fn page_host(id: u64, html: &str) -> Rc<RefCell<Host>> {
    let host = Rc::new(RefCell::new(Host::default()));
    host.borrow().store.borrow_mut().pages.insert(
      id,
      crate::render::Page {
        doc: crate::dom::Document::parse(html),
        dirty: false,
        ..Default::default()
      },
    );
    host
  }

  #[test]
  fn access_follows_roles_and_prefixes() {
    let (main, preload, page) = (Role::Main, Role::Preload(1), Role::Renderer(1));
    let check = |role, op: &str| access(role, op).map_err(|error| error.to_string());
    for op in ["log", "bridge.dispatch", "web.fetch", "web."] {
      for role in [main, preload, page] {
        assert!(check(role, op).is_ok(), "{op}");
      }
    }
    for (op, roles) in [
      ("node.loop", [true, true, false]),
      ("cwd", [true, true, false]),
      ("window", [true, false, false]),
      ("app.x", [true, false, false]),
      ("native.dialog", [true, false, false]),
      ("native.clipboard.read", [true, true, false]),
      ("native.clipboard.writeBuffer", [true, true, false]),
      ("native.dialog.showMessageBoxSync", [true, false, false]),
      ("native.image", [true, true, false]),
      ("native.imagex", [true, false, false]),
      ("bridge.expose", [false, true, false]),
      ("bridge.exposures", [false, false, true]),
      ("dom.open", [false, true, true]),
      ("dom.openx", [false, false, true]),
      ("terminal.write", [false, true, true]),
      ("web.serve.start", [true, false, false]),
      ("web.serve", [true, true, true]),
      ("web.tcp.connect", [true, true, false]),
    ] {
      for (role, allowed) in [main, preload, page].into_iter().zip(roles) {
        assert_eq!(check(role, op).is_ok(), allowed, "{op} {role:?}");
      }
    }
    for op in ["", ".", "x", "dom", "log.x", "bridge.x", "nodex.loop"] {
      assert_eq!(
        check(main, op),
        Err(format!("Unsupported host operation: {op}"))
      );
    }
    assert_eq!(
      check(page, "node.loop"),
      Err("node.loop is unavailable in page scripts".into())
    );
    assert_eq!(
      check(preload, "window"),
      Err("window is only available in the main context".into())
    );
    assert_eq!(
      check(preload, "dom.x"),
      Err("Unsupported host operation: dom.x".into())
    );
  }

  #[test]
  fn bundled_chunks_keep_nul_bytes_and_non_ascii_text() {
    let host = Rc::new(RefCell::new(Host::default()));
    let scripts = std::sync::Arc::new(std::collections::HashMap::from([
      (
        "script-1.js".to_owned(),
        bytes::Bytes::from_static(
          b"globalThis.a = `x\0y`.length; globalThis.f = function f() { return 1 };",
        ),
      ),
      (
        "script-2.js".to_owned(),
        bytes::Bytes::from("globalThis.b = '\u{4f60}\u{597d}';"),
      ),
    ]));
    host.borrow_mut().update_app(|app| app.scripts = scripts);
    let main = JsContext::new(JavaScriptCore::load().unwrap(), host, Role::Main).unwrap();
    let script = "__appsChunk('script-1.js'); __appsChunk('script-2.js'); \
            [a, f.toString(), b.length, b.charCodeAt(0)].join('|')";
    assert_eq!(
      main.eval(script, "test").unwrap(),
      "3|function f() { return 1 }|2|20320"
    );
  }

  #[test]
  fn the_vm_keeps_each_chunk_once_and_frees_it_with_itself() {
    let chunk = bytes::Bytes::from(b"globalThis.runs = (globalThis.runs ?? 0) + 1".to_vec());
    let host = Rc::new(RefCell::new(Host::default()));
    let scripts = std::collections::HashMap::from([("script-1.js".to_owned(), chunk.clone())]);
    host
      .borrow_mut()
      .update_app(|app| app.scripts = std::sync::Arc::new(scripts));
    let api = JavaScriptCore::load().unwrap();
    let main = JsContext::new(api.clone(), host.clone(), Role::Main).unwrap();
    let script = "__appsChunk('script-1.js'); __appsChunk('script-1.js'); runs";
    assert_eq!(main.eval(script, "test").unwrap(), "2");
    assert_eq!(api.chunks.borrow().len(), 1);
    drop((main, api, host));
    assert!(chunk.is_unique());
  }

  #[test]
  fn host_calls_borrow_bytes_after_the_getters_of_buffer_lists_ran() {
    let main = JsContext::new(JavaScriptCore::load().unwrap(), Rc::default(), Role::Main).unwrap();
    main
      .engine
      .install(true, &[("testNative", crate::host::ops::call)]);
    // The getter detaches the data that an earlier argument names.
    let script = "const data = new Uint8Array(8).fill(1), list = [];\
      Object.defineProperty(list, 0, { get() { data.buffer.transfer(); return new Uint8Array(1); } });\
      testNative('web.crypto.aes', 'ctr', new Uint8Array(16), new Uint8Array(16), data, list, 0, 128, null).length";
    assert_eq!(main.eval(script, "test").unwrap(), "0");
  }

  #[test]
  fn mapped_scripts_run_in_place_and_keep_their_mapping() {
    let map = |source: &[u8]| {
      let mut map = memmap2::MmapMut::map_anon(source.len()).unwrap();
      map.copy_from_slice(source);
      let map = std::sync::Arc::new(map.make_read_only().unwrap());
      add_mapped(std::sync::Arc::downgrade(&map));
      map
    };
    let ascii = map(b"globalThis.f = function f() { return 'in place' }; f.toString()");
    let wide = map("globalThis.b = '\u{4f60}\u{597d}'; b.length".as_bytes());
    let main = JsContext::new(JavaScriptCore::load().unwrap(), Rc::default(), Role::Main).unwrap();
    let run = |source: &[u8]| main.eval(std::str::from_utf8(source).unwrap(), "test");
    assert_eq!(run(&ascii).unwrap(), "function f() { return 'in place' }");
    assert_eq!(run(&wide).unwrap(), "2");
    assert_eq!(std::sync::Arc::strong_count(&ascii), 2);
    assert_eq!(std::sync::Arc::strong_count(&wide), 1);
  }

  #[test]
  fn dispatched_clicks_run_activation_behavior() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body></body>");
    let page = JsContext::new(api, host, Role::Renderer(1)).unwrap();
    let script = "const box = document.createElement('input'); box.type = 'checkbox'; \
            document.body.append(box); const seen = []; box.addEventListener('change', () => seen.push('change')); \
            box.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true })); \
            const plain = document.createElement('input'); plain.type = 'checkbox'; \
            plain.dispatchEvent(new Event('click')); [box.checked, seen[0], plain.checked].join()";
    assert_eq!(page.eval(script, "test").unwrap(), "true,change,false");
  }

  #[test]
  fn storage_listeners_and_channels_make_no_host_calls_in_idle_tasks() {
    let api = JavaScriptCore::load().unwrap();
    let calls = |setup: &str| {
      let page = JsContext::new(
        api.clone(),
        page_host(1, "<body></body>"),
        Role::Renderer(1),
      )
      .unwrap();
      page.eval(setup, "setup").unwrap();
      page.tick().unwrap();
      let start = crate::host::ops::HOST_CALLS.with(std::cell::Cell::get);
      page
        .eval(
          "globalThis.n = 0; const next = () => { if (++n < 20) setTimeout(next, 0); }; next(); ''",
          "test",
        )
        .unwrap();
      while page.eval("String(n)", "test").unwrap() != "20" {
        page.tick().unwrap();
      }
      crate::host::ops::HOST_CALLS.with(std::cell::Cell::get) - start
    };
    let base = calls("''");
    assert_eq!(
      calls(
        "addEventListener('storage', () => {}); onstorage = () => {}; new BroadcastChannel('idle'); ''"
      ),
      base
    );
  }

  #[test]
  fn images_ask_for_sizes_once_per_choice() {
    let api = JavaScriptCore::load().unwrap();
    let calls = |srcset: &str| {
      let page = JsContext::new(
        api.clone(),
        page_host(1, "<body></body>"),
        Role::Renderer(1),
      )
      .unwrap();
      page.tick().unwrap();
      let start = crate::host::ops::HOST_CALLS.with(std::cell::Cell::get);
      page
        .eval(&format!("const image = document.createElement('img'); image.sizes = 'calc(50vw - 10px)'; image.srcset = '{srcset}'; ''"), "test")
        .unwrap();
      // The image chooses in a microtask, before the eval returns. Its load comes later.
      crate::host::ops::HOST_CALLS.with(std::cell::Cell::get) - start
    };
    // Both choose the same 400w source.
    assert_eq!(
      calls(
        "data:image/png;base64,AA 100w, data:image/png;base64,AB 200w, data:image/png;base64,AC 300w, data:image/png;base64,AD 400w"
      ),
      calls("data:image/png;base64,AD 400w")
    );
  }

  #[test]
  fn channel_messages_are_tasks_and_file_readers_finish() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body></body>");
    let page = JsContext::new(api, host, Role::Renderer(1)).unwrap();
    let script = "globalThis.seen = []; const { port1, port2 } = new MessageChannel(); \
            port1.onmessage = () => seen.push('message'); port2.postMessage(0); \
            Promise.resolve().then(() => seen.push('microtask')); \
            const reader = new FileReader(); reader.onload = () => seen.push(reader.result); \
            reader.readAsDataURL(new Blob(['hi'], { type: 'text/plain' })); ''";
    page.eval(script, "test").unwrap();
    assert_eq!(page.eval("seen.join()", "test").unwrap(), "microtask");
    for _ in 0..200 {
      page.tick().unwrap();
      if page.eval("String(seen.length)", "test").unwrap() == "3" {
        break;
      }
      std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(
      page.eval("seen.join()", "test").unwrap(),
      "microtask,message,data:text/plain;base64,aGk="
    );
  }

  #[test]
  fn contexts_isolate_privileges_and_share_dom_only() {
    let api = JavaScriptCore::load().unwrap();
    assert!(
      crate::node::ffi::State::default()
        .call(
          &api,
          ptr::null_mut(),
          Role::Renderer(1),
          &serde_json::json!({"op":"info"}),
          &[]
        )
        .is_err()
    );
    let host = page_host(1, "<body><p id='value'>before</p></body>");
    let main = JsContext::new(api.clone(), host.clone(), Role::Main).unwrap();
    let preload = JsContext::new(api.clone(), host.clone(), Role::Preload(1)).unwrap();
    let page = JsContext::new(api, host.clone(), Role::Renderer(1)).unwrap();
    assert_eq!(main.eval("typeof process.cwd", "test").unwrap(), "function");
    assert_eq!(
      preload.eval("process.versions.apps", "test").unwrap(),
      crate::VERSION
    );
    assert_eq!(
            page.eval(
                "typeof process + ':' + typeof __apps + ':' + typeof __appsNative + ':' + typeof __appsFFINative + ':' + typeof __appsFFI",
                "test"
            )
            .unwrap(),
            "undefined:undefined:undefined:undefined:undefined"
        );
    page
      .eval(
        "document.querySelector('#value').textContent = 'after'",
        "test",
      )
      .unwrap();
    assert!(host.borrow().store.borrow().pages[&1].dirty);
    assert_eq!(
      page
        .eval("document.querySelector('#value').textContent", "test")
        .unwrap(),
      "after"
    );
    assert!(
      host
        .borrow_mut()
        .call(
          Role::Renderer(1),
          "fs.read",
          serde_json::json!(["Cargo.toml", "utf8"])
        )
        .is_err()
    );
    assert!(
      host
        .borrow_mut()
        .call(Role::Preload(1), "window", serde_json::json!([]))
        .is_err()
    );
  }
  #[test]
  fn pages_cannot_turn_strings_into_code() {
    let host = page_host(1, "<body></body>");
    host
      .borrow_mut()
      .update_app(|app| app.features = crate::bundle::Features::NONE);
    let page = JsContext::new(JavaScriptCore::load().unwrap(), host, Role::Renderer(1)).unwrap();
    for code in [
      "eval('1')",
      "globalThis['ev'+'al']('1')",
      "new Function('return 1')",
      "Function('return 1')",
      "(()=>{}).constructor('return 1')",
      "Object.getPrototypeOf(async function(){}).constructor('')",
      "Object.getPrototypeOf(function*(){}).constructor('')",
      "Object.getPrototypeOf(async function*(){}).constructor('')",
      "Reflect.construct(Function, ['return 1'])",
      "__appsCompile('1')",
      "this.__appsCompile('1')",
    ] {
      assert!(page.eval(code, "test").is_err(), "{code}");
    }
    assert_eq!(
            page.eval("(function(){}) instanceof Function && Function.prototype.constructor === Function && typeof Function", "test").unwrap(),
            "function"
        );
    page.eval("globalThis.imported='pending';import('data:text/javascript,globalThis.imported=1').then(()=>imported='ran',()=>imported='blocked');typeof ShadowRealm", "test").map(|kind| assert_eq!(kind, "undefined")).unwrap();
    page.tick().unwrap();
    assert_ne!(page.eval("imported", "test").unwrap(), "ran");
    assert_eq!(
      page
        .eval_page(
          "globalThis.later=this.__appsCompile;this.__appsCompile('20+22','page')",
          "page"
        )
        .unwrap(),
      "42"
    );
    assert!(page.eval("later('1','page')", "test").is_err());
    assert_eq!(page.eval_page("later('1','page')", "page").unwrap(), "1");
  }

  #[test]
  fn runaway_page_scripts_stop_but_main_keeps_running() {
    let api = JavaScriptCore::load().unwrap();
    // The stop list is global, so this page has an id no other test uses.
    let host = page_host(900, "<body></body>");
    let main = JsContext::new(api.clone(), host.clone(), Role::Main).unwrap();
    let page = JsContext::new(api.clone(), host, Role::Renderer(900)).unwrap();
    api.limit(0.2, page_limit, ptr::null_mut());
    stop_page(900);
    assert!(page.eval("while(true){}", "test").is_err());
    page_stopped(900);
    assert_eq!(page.eval("1+1", "test").unwrap(), "2");
    let started = std::time::Instant::now();
    assert_eq!(
      main
        .eval(
          "let n=0;const end=performance.now()+500;while(performance.now()<end)n++;n>0",
          "test"
        )
        .unwrap(),
      "true"
    );
    assert!(started.elapsed() >= std::time::Duration::from_millis(500));
  }

  #[test]
  fn timers_and_node_path() {
    let engine = JsContext::new(
      JavaScriptCore::load().unwrap(),
      Rc::new(RefCell::new(Host::default())),
      Role::Main,
    )
    .unwrap();
    assert_eq!(
      engine
        .eval("__apps.path.posix.normalize('/a//b/../c/')", "test")
        .unwrap(),
      "/a/c/"
    );
    assert_eq!(
      engine
        .eval("__apps.path.posix.relative('/a/b', '/a/c')", "test")
        .unwrap(),
      "../c"
    );
    assert_eq!(
      engine
        .eval("__apps.path.win32.join('C:\\\\a','b','..','c')", "test")
        .unwrap(),
      "C:\\a\\c"
    );
    engine
      .eval("globalThis.fired=0;setTimeout(()=>fired++,0)", "test")
      .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert_eq!(engine.tick().unwrap(), -1);
    assert_eq!(engine.eval("fired", "test").unwrap(), "1");
    engine
      .eval("Date.now=()=>0;setTimeout(()=>fired++,5.5)", "test")
      .unwrap();
    let delay = engine.tick().unwrap();
    assert!((1..=6).contains(&delay), "{delay}");
    std::thread::sleep(std::time::Duration::from_millis(delay as u64));
    assert_eq!(engine.eval("__appsDelay()", "test").unwrap(), "0");
    assert_eq!(engine.tick().unwrap(), -1);
    assert_eq!(engine.eval("fired", "test").unwrap(), "2");
    assert_eq!(
      engine
        .eval("try{queueMicrotask(1)}catch(e){e.constructor.name}", "test")
        .unwrap(),
      "TypeError"
    );
    engine
      .eval("queueMicrotask(()=>{throw new Error('boom')})", "test")
      .unwrap();
    engine.tick().unwrap();
    engine
            .eval("process.on('uncaughtException',e=>globalThis.caught=e.message);queueMicrotask(()=>{throw new Error('again')})", "test")
            .unwrap();
    engine.tick().unwrap();
    assert_eq!(engine.eval("caught", "test").unwrap(), "again");
  }

  #[test]
  fn page_timers_clamp_deep_nesting() {
    let host = page_host(1, "<body></body>");
    let page = JsContext::new(JavaScriptCore::load().unwrap(), host, Role::Renderer(1)).unwrap();
    page.eval(
            "globalThis.runs=0;const loop=()=>{runs++;setTimeout(loop,0)};setTimeout(loop,0);queueMicrotask(()=>{throw new Error('reported')})",
            "test",
        )
        .unwrap();
    for _ in 0..5 {
      assert_eq!(page.tick().unwrap(), 0);
    }
    let started = std::time::Instant::now();
    let delay = page.tick().unwrap();
    assert!(
      delay >= 3 || started.elapsed() >= std::time::Duration::from_millis(3),
      "{delay}"
    );
    assert_eq!(page.eval("runs", "test").unwrap(), "6");
  }

  // Tests that make development pages hold this, because `bundle::DEV` is one flag for the process.
  static DEV: std::sync::Mutex<()> = std::sync::Mutex::new(());

  #[test]
  fn dev_swaps_of_link_sheets_reach_every_link_of_the_url() {
    let _dev = DEV
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::bundle::DEV.store(true, std::sync::atomic::Ordering::Relaxed);
    let host = Rc::new(RefCell::new(Host::default()));
    host.borrow_mut().app = Rc::new(crate::bundle::AppInfo {
      scripts: std::sync::Arc::new(std::collections::HashMap::from([(
        "sheet-themes/dark.css".into(),
        bytes::Bytes::from_static(b".x { width: 10px }"),
      )])),
      ..Default::default()
    });
    let mut page = crate::render::Page {
      doc: crate::bundle::page(
        "<html><head><link id=theme rel=stylesheet href=themes/light.css apps-sheet='.x { width: 20px }'></head><body><div id=a class=x></div></body></html>",
      ),
      ..Default::default()
    };
    page.state.base = Some(url::Url::parse("apps:///index.html").unwrap());
    host.borrow().store.borrow_mut().pages.insert(1, page);
    let page = JsContext::new(JavaScriptCore::load().unwrap(), host, Role::Renderer(1)).unwrap();
    crate::bundle::DEV.store(false, std::sync::atomic::Ordering::Relaxed);
    page
      .call("__appsSetLocation", &["\"apps:///index.html\""])
      .unwrap();
    page.call("__appsImages", &[]).unwrap();
    let width = "getComputedStyle(document.getElementById('a')).width";
    page
      .eval("const link = document.createElement('link'); link.rel = 'stylesheet'; link.href = '/themes/dark.css'; document.head.append(link); ''", "test")
      .unwrap();
    assert_eq!(page.eval(width, "test").unwrap(), "10px");
    // A change of a file that a script names reaches the links that show it.
    page
      .call(
        "__appsSheets",
        &[r#"[["sheet-themes/dark.css", ".x { width: 30px }"]]"#],
      )
      .unwrap();
    assert_eq!(page.eval(width, "test").unwrap(), "30px");
    // A change of an HTML link sheet reaches a script link that is set to its URL later.
    let theme = page
      .eval("String(document.getElementById('theme')._id)", "test")
      .unwrap();
    page
      .call(
        "__appsSheets",
        &[&format!(r#"[[{theme}, ".x {{ width: 40px }}"]]"#)],
      )
      .unwrap();
    page
      .eval("link.href = 'themes/light.css'; ''", "test")
      .unwrap();
    assert_eq!(page.eval(width, "test").unwrap(), "40px");
    page
      .eval("link.href = '/themes/dark.css'; ''", "test")
      .unwrap();
    assert_eq!(page.eval(width, "test").unwrap(), "30px");
    // URLs of the app scheme without a path load no sheet.
    for href in ["apps:", "apps:?a", "apps://host"] {
      page
        .eval(&format!("link.href = '{href}'; ''"), "test")
        .unwrap();
      assert_eq!(page.eval(width, "test").unwrap(), "40px", "{href}");
    }
  }

  #[test]
  fn page_code_cannot_fake_native_input() {
    let _dev = DEV
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Development pages of `apps run` get more hooks, but no more globals.
    for dev in [false, true] {
      crate::bundle::DEV.store(dev, std::sync::atomic::Ordering::Relaxed);
      let api = JavaScriptCore::load().unwrap();
      let page = JsContext::new(api, page_host(1, "<body></body>"), Role::Renderer(1)).unwrap();
      crate::bundle::DEV.store(false, std::sync::atomic::Ordering::Relaxed);
      assert_eq!(page.call("__appsSheets", &["[]"]).is_ok(), dev);
      page.call("__appsLoaded", &[]).unwrap();
      let fake = "globalThis.seen = Object.getOwnPropertyNames(globalThis).filter(name => name.startsWith('__apps')); document.addEventListener('paste', event => seen.push('paste')); document.addEventListener('DOMContentLoaded', () => seen.push('loaded')); for (const fake of [() => __appsClipboard('paste', 'x'), () => __appsLoaded(), () => __appsDispatch('keydown', [], { key: 'a' })]) try { fake(); } catch {} globalThis.__appsDispatch = () => seen.push('replaced'); for (const name of ['__appsGPUPoll', '__appsStart', '__appsNext', '__appsAgent']) Object.defineProperty(Object.prototype, name, { configurable: true, get() { if (this !== globalThis) seen.push(name + ' getter'); } }); const probe = name => function probe() { if (probe.caller) seen.push(name + ' caller'); }; requestAnimationFrame(probe('frame')); setTimeout(probe('timer'), 0); document.body.addEventListener('click', probe('listener'));";
      page.eval_page(fake, "page").unwrap();
      page
        .call("__appsDispatch", &["\"window:focus\"", "[]"])
        .unwrap();
      let ids = page
        .eval(
          "JSON.stringify([document.body._id, document.documentElement._id, document._id])",
          "test",
        )
        .unwrap();
      page.call("__appsDispatch", &["\"click\"", &ids]).unwrap();
      page.call("__appsAnimationFrame", &[]).unwrap();
      page.tick().unwrap();
      page.eval_page(NEXT, "page").unwrap();
      assert_eq!(page.eval("seen.join()", "test").unwrap(), "");
    }
  }

  #[test]
  fn timer_callbacks_get_the_window_in_pages_and_the_timeout_in_main() {
    let api = JavaScriptCore::load().unwrap();
    let page = JsContext::new(
      api.clone(),
      page_host(1, "<body></body>"),
      Role::Renderer(1),
    )
    .unwrap();
    let main = JsContext::new(api, Rc::default(), Role::Main).unwrap();
    for engine in [&page, &main] {
      engine
        .eval_page("setTimeout(function () { globalThis.seen = this === globalThis ? 'window' : this?.constructor?.name; }, 0)", "test")
        .unwrap();
      for _ in 0..20 {
        let delay = engine.tick().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(delay.clamp(0, 5) as u64));
      }
    }
    assert_eq!(page.eval("seen", "test").unwrap(), "window");
    assert_eq!(
      main.eval("String(globalThis.seen)", "test").unwrap(),
      "Timeout"
    );
  }

  #[test]
  fn a_closed_preload_tells_its_page_its_name() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body></body>");
    let preload = JsContext::new(api.clone(), host.clone(), Role::Preload(1)).unwrap();
    let page = JsContext::new(api, host, Role::Renderer(1)).unwrap();
    page
      .eval_page(
        "const hooks = this.__appsInternal, real = hooks.__appsBridgeClosed; hooks.__appsBridgeClosed = source => { globalThis.closed = typeof source + ' ' + source; return real(source); }",
        "test",
      )
      .unwrap();
    drop(preload);
    assert_eq!(page.eval("closed", "test").unwrap(), "string preload:1");
  }

  #[test]
  fn lone_surrogates_cross_the_bridge_and_bytes_stay_rooted() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body></body>");
    let preload = JsContext::new(api.clone(), host.clone(), Role::Preload(1)).unwrap();
    let page = JsContext::new(api.clone(), host, Role::Renderer(1)).unwrap();
    preload
            .eval(
                "__apps.contextBridge.exposeInMainWorld('api',{text:'a\\ud83d',echo:value=>value+'\\udc00'})",
                "test",
            )
            .unwrap();
    page.call("__appsSyncBridge", &[]).unwrap();
    assert_eq!(
      page
        .eval("JSON.stringify([api.text, api.echo('b')])", "test")
        .unwrap(),
      r#"["a\ud83d","b\udc00"]"#,
      "Lone surrogates cross the bridge"
    );
    page.eval(
            "globalThis.items=[];Object.defineProperty(items,0,{get:()=>new Uint8Array(1<<16).fill(7)});Object.defineProperty(items,1,{get:()=>new Uint8Array(4)})",
            "test",
        )
        .unwrap();
    let items = api.global_value(page.engine.ptr(), "items");
    let (buffers, roots) = payload::input(&api, page.engine.ptr(), items).unwrap();
    page.eval("delete globalThis.items", "test").unwrap();
    page.collect_garbage();
    page
      .eval(
        "globalThis.junk=Array.from({length:64},()=>new Uint8Array(1<<16).fill(1))",
        "test",
      )
      .unwrap();
    assert!(buffers[0].len() == 1 << 16 && buffers[0].iter().all(|&byte| byte == 7));
    drop(roots);
  }

  #[test]
  fn preload_document_handles_are_released() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body></body>");
    let preload = JsContext::new(api.clone(), host.clone(), Role::Preload(1)).unwrap();
    let page = JsContext::new(api, host, Role::Renderer(1)).unwrap();
    page.eval("globalThis.made=[];const create=document.createElement.bind(document);document.createElement=name=>{const node=create(name);made.push(new WeakRef(node));return node}", "test").unwrap();
    preload
            .eval("(()=>{for(let i=0;i<1000;i++)document.createElement('div').id='x'+i})();document.body===document.body", "test")
            .map(|same| assert_eq!(same, "true"))
            .unwrap();
    let live = || {
      page
        .eval("made.filter(made=>made.deref()).length", "test")
        .unwrap()
        .parse::<usize>()
        .unwrap()
    };
    assert_eq!(live(), 1000);
    for _ in 0..20 {
      preload.collect_garbage();
      preload.tick().unwrap();
      page.collect_garbage();
      page.call("__appsDomSweep", &["true"]).unwrap();
      if live() < 500 {
        break;
      }
    }
    assert!(live() < 500, "{}", live());
    assert_eq!(
      preload.eval("document.body.tagName", "test").unwrap(),
      "BODY"
    );
  }

  #[test]
  fn replaced_rows_free_without_gc() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body><div id=list></div></body>");
    let page = JsContext::new(api, host.clone(), Role::Renderer(1)).unwrap();
    assert_eq!(
            page.eval_page("customElements.define('x-row', class extends HTMLElement {});const list = document.getElementById('list');for (let i = 0; i < 50; i++) { list.innerHTML = '<div><span>a</span><span>b</span></div>'.repeat(20); list.insertAdjacentHTML('beforeend', '<p><b>c</b></p>'.repeat(20)); this.__appsInternal.__appsDomSweep(); }const kept = list.firstChild, observer = new MutationObserver(() => {});observer.observe(list, { childList: true });list.innerHTML = '<i>x</i>';const records = observer.takeRecords();this.__appsInternal.__appsDomSweep();[kept.textContent, kept.isConnected, records.length, records[0].removedNodes.length, records[0].removedNodes[0] === kept, list.textContent].join()", "test").unwrap(),
            "ab,false,1,40,true,x"
        );
    let host = host.borrow().store.clone();
    let host = host.borrow();
    let used = host.pages[&1].doc.nodes.len() - host.pages[&1].state.tree.free_count();
    assert!(used < 400, "{used}");
  }

  #[test]
  fn resize_observers_see_style_changes_after_the_next_layout() {
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(
      1,
      "<body><div id=box style='width:100px;padding:5px'></div></body>",
    );
    let page = JsContext::new(api, host.clone(), Role::Renderer(1)).unwrap();
    let id: usize = page
            .eval("const box = document.getElementById('box');globalThis.seen = [];new ResizeObserver(entries => seen.push(entries[0].contentRect.width)).observe(box);box._id", "test")
            .unwrap()
            .parse()
            .unwrap();
    let layout = || {
      let host = host.borrow().store.clone();
      let mut host = host.borrow_mut();
      let bounds = &mut host.state(1).geometry.mirror;
      bounds.insert(id, [0., 0., 110., 10.]);
      bounds.touch();
    };
    layout();
    page.call("__appsObserve", &["true"]).unwrap();
    page
      .eval(
        "box.style.padding = '10px'; box.style.width = '90px'",
        "test",
      )
      .unwrap();
    page.call("__appsObserve", &["true"]).unwrap();
    page
      .eval("getComputedStyle(box).paddingLeft", "test")
      .unwrap();
    layout();
    assert_eq!(
      page
        .eval_page(
          "this.__appsInternal.__appsObserve(true); seen.join()",
          "test"
        )
        .unwrap(),
      "100,90"
    );
  }

  #[test]
  fn contexts_reach_only_their_host_operations() {
    for (role, op, allowed) in [
      (Role::Main, "native.poll", true),
      (Role::Main, "dom.batch", false),
      (Role::Main, "unknown", false),
      (Role::Preload(1), "native.poll", false),
      (Role::Preload(1), "native.menu.popup", false),
      (Role::Preload(1), "native.shortcut.register", false),
      (Role::Preload(1), "native.theme.set", false),
      (Role::Preload(1), "native.clipboard.readText", true),
      (Role::Preload(1), "native.shell.openExternal", true),
      (Role::Preload(1), "native.image", true),
      (Role::Preload(1), "window", false),
      (Role::Preload(1), "app.path", false),
      (Role::Preload(1), "browser.create", false),
      (Role::Preload(1), "web.serve.listen", false),
      (Role::Preload(1), "node.fs.read", true),
      (Role::Preload(1), "info", true),
      (Role::Renderer(1), "native.clipboard.readText", false),
      (Role::Renderer(1), "node.fs.read", false),
      (Role::Renderer(1), "child.spawn", false),
      (Role::Renderer(1), "pty.spawn", false),
      (Role::Renderer(1), "web.tcp.connect", false),
      (Role::Renderer(1), "web.fetch", true),
      (Role::Renderer(1), "infox", false),
    ] {
      assert_eq!(access(role, op).is_ok(), allowed, "{role:?} {op}");
    }
    let api = JavaScriptCore::load().unwrap();
    let host = page_host(1, "<body></body>");
    let preload = JsContext::new(api.clone(), host.clone(), Role::Preload(1)).unwrap();
    assert_eq!(
            preload
                .eval(
                    "['app','BrowserWindow','webContents','session','dialog','Menu','Tray','globalShortcut','nativeTheme','screen','systemPreferences','powerMonitor','powerSaveBlocker','safeStorage','Notification'].filter(name=>__apps[name]!==undefined).join()",
                    "test"
                )
                .unwrap(),
            ""
        );
    assert_eq!(
            preload
                .eval(
                    "['clipboard','shell','nativeImage','contextBridge','ipcRenderer','webUtils','webFrame'].filter(name=>!__apps[name]).join()",
                    "test"
                )
                .unwrap(),
            ""
        );
    let page = JsContext::new(api, host, Role::Renderer(1)).unwrap();
    let binding = binding(page.engine.ptr()).unwrap();
    let open = |args| {
      dispatch(&binding, page.engine.ptr(), "dom.open", args)
        .unwrap_err()
        .to_string()
    };
    for args in [
      serde_json::json!(["webview", "call", 1, {"method":"constructor","args":[]}]),
      serde_json::json!(["webview", "call", 1, {"method":"getURL","args":[],"reply":"1)"}]),
      serde_json::json!(["webview", "call", "1", {"method":"getURL","args":[]}]),
      serde_json::json!(["closed", "1"]),
    ] {
      assert_eq!(open(args.clone()), "Invalid window request", "{args}");
    }
    assert_eq!(
      open(serde_json::json!(["webview", "call", 1, {"method":"getURL","args":[]}])),
      "The main process is unavailable"
    );
    let picker = |picker| {
      dispatch(
        &binding,
        page.engine.ptr(),
        "dom.filePicker",
        serde_json::json!([picker]),
      )
      .is_ok()
    };
    assert!(!picker(
      serde_json::json!({"id":"1);evil(","multiple":false,"directory":false,"accept":""})
    ));
    assert!(picker(
      serde_json::json!({"id":1,"multiple":false,"directory":false,"accept":""})
    ));
    let popup = |items| {
      dispatch(
        &binding,
        page.engine.ptr(),
        "dom.selectPopup",
        serde_json::json!([{"id":1,"x":0,"y":0,"width":9,"selected":-1,"items":items}]),
      )
      .is_ok()
    };
    assert!(!popup(serde_json::json!([["a", "0);evil("]])));
    assert!(popup(serde_json::json!([["a", 1], null])));
    for op in ["node.poll", "child.spawn", "pty.spawn"] {
      let error = dispatch(&binding, page.engine.ptr(), op, serde_json::json!([])).unwrap_err();
      assert!(
        error.to_string().contains("unavailable in page scripts"),
        "{op}"
      );
    }
  }
}
