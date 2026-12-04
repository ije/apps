mod debug;
mod profile;
mod source_map;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use debug::{debugger, location, name, state};
use profile::{profile, profile_thread};
use serde_json::{Value, json};
use source_map::{SourceMap, compact};
use std::{
  cell::{OnceCell, RefCell},
  collections::{BTreeMap, HashMap, VecDeque},
  ffi::{CString, c_char, c_void},
  hash::BuildHasher,
  io::{BufRead, BufReader, IoSlice, Read, Write},
  net::{TcpListener, TcpStream},
  rc::Rc,
  sync::{
    Mutex, MutexGuard, OnceLock, PoisonError,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc,
  },
  time::{Duration, Instant},
};

// The reply, ok, JSON value or error text, and an optional PNG.
type Done = extern "C" fn(*mut c_void, bool, *const u8, usize, *const u8, usize);

#[repr(C)]
pub struct Host {
  connect: extern "C" fn(usize) -> i32,
  inspect: extern "C" fn(usize, *const u8, usize) -> bool,
  messages: extern "C" fn(*mut c_void, extern "C" fn(*mut c_void, usize, *const u8, usize)),
  contexts: extern "C" fn(*mut c_void, extern "C" fn(*mut c_void, usize, u32, u64)),
  wake: extern "C" fn(u64),
  call: extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize, *mut c_void, Done),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
  Main,
  Preload(u64),
  Renderer(u64),
}

struct Answer {
  value: Value,
  image: Option<Vec<u8>>,
}

impl From<Value> for Answer {
  fn from(value: Value) -> Self {
    Self { value, image: None }
  }
}

type Reply = mpsc::Sender<Result<Answer>>;
type Waiter = Box<dyn FnOnce(Result<Value>)>;

struct Call {
  tool: String,
  args: Value,
  reply: Reply,
}

struct Pause {
  seq: u64,
  thread: Option<u64>,
  role: Role,
  at: String,
}

struct Posted {
  result: mpsc::Receiver<Result<Answer>>,
  thread: Option<u64>,
  seq: u64,
}

struct Script {
  url: String,
  // A source map URL, or for a big inline map only its sources and mappings as JSON. Parsing takes it.
  raw: RefCell<String>,
  map: OnceCell<Option<Rc<SourceMap>>>,
}

#[derive(Default)]
struct Session {
  scripts: HashMap<String, Script>,
  breakpoints: Vec<(String, String)>,
  debugging: bool,
}

struct Profile {
  tracked: Vec<(usize, String)>,
  attached: Vec<usize>,
}

#[derive(Default)]
struct State {
  next: u64,
  // Only ids that `request` waits for. Other answers are dropped.
  responses: HashMap<u64, Option<Result<Value, String>>>,
  waiting: HashMap<u64, (Instant, Waiter)>,
  sessions: HashMap<usize, Session>,
  paused: Option<(usize, Value)>,
  stepping: Option<Reply>,
  profile: Option<Profile>,
  samples: Vec<(usize, Value)>,
}

static HOST: OnceLock<&'static Host> = OnceLock::new();
static MAIN: OnceLock<mpsc::Sender<Call>> = OnceLock::new();
static PAGES: Mutex<BTreeMap<u64, mpsc::Sender<Call>>> = Mutex::new(BTreeMap::new());
static PAUSES: Mutex<Vec<Pause>> = Mutex::new(Vec::new());
static PAUSE_SEQ: AtomicU64 = AtomicU64::new(0);
// Main code and all pages share one thread, whose page key is 0.
static ONE_THREAD: AtomicBool = AtomicBool::new(false);
// The start, the process CPU time then, and the threads that profile.
type Running = (Instant, f64, Vec<Option<u64>>);
static PROFILE: Mutex<Option<Running>> = Mutex::new(None);
// The last 1000 console messages, the number of the newest one, and the newest one that `console` without
// `since` gave.
static LOGS: Mutex<(VecDeque<String>, u64, u64)> = Mutex::new((VecDeque::new(), 0, 0));

thread_local! {
    static CHANNEL: OnceCell<(mpsc::Receiver<Call>, u64)> = const { OnceCell::new() };
    static MAIN_CHANNEL: OnceCell<mpsc::Receiver<Call>> = const { OnceCell::new() };
    static STATE: RefCell<State> = RefCell::default();
    static FRAMES: RefCell<Option<Vec<(u64, Duration)>>> = const { RefCell::new(None) };
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const PAUSED: &str = "The app is paused in the debugger. Resume it with the debugger tool first";

// Pages can redefine globals, so this formatter uses only syntax and builtins it checks itself.
const SHOW: &str = r#"function(){const seen=new WeakSet(),plain=(v,d)=>{if(typeof v==='bigint')return v+'n';if(typeof v==='symbol'||v===undefined)return String(v);if(typeof v==='function')return`[Function ${v.name||'(anonymous)'}]`;if(v===null||typeof v!=='object')return v;if(typeof Node==='function'&&v instanceof Node)return String(v.outerHTML??v.textContent??'').slice(0,4000);if(v instanceof Error)return`${v.name}: ${v.message}`+(v.stack?'\n'+v.stack:'');if(v instanceof Date)return v.toISOString();if(seen.has(v))return'[Circular]';if(d>4)return Array.isArray(v)?`[Array(${v.length})]`:`[${v.constructor?.name??'Object'}]`;seen.add(v);if(v instanceof Map||v instanceof Set||Array.isArray(v)||ArrayBuffer.isView(v))return Array.from(v).slice(0,100).map(e=>plain(e,d+1));const o={};for(const k of Object.keys(v).slice(0,100)){try{o[k]=plain(v[k],d+1)}catch{o[k]='[Thrown]'}}return o},show=v=>{const p=plain(v,0),s=typeof p==='string'?p:JSON.stringify(p)??String(p);return s.length>120&&typeof p==='object'?JSON.stringify(p,null,1):s};return this instanceof Promise?this.then(show,e=>{throw show(e)}):show(this)}"#;

// A client must name this token as the first part of each path. `apps run` keeps the port and the token in the
// file of APPS_DEVTOOLS_MCP_FILE, so they stay the same when the app starts again.
static TOKEN: OnceLock<String> = OnceLock::new();
// Connections that showed the token, and the ones that did not yet, by id with the time of their accept. A new
// connection pushes out the old ones without the token, so they cannot take the place of the developer's tools.
static CLIENTS: AtomicUsize = AtomicUsize::new(0);
type Strangers = VecDeque<(u64, TcpStream)>;
static STRANGERS: Mutex<Strangers> = Mutex::new(VecDeque::new());

#[unsafe(no_mangle)]
pub extern "C" fn apps_devtools_mcp_start(port: u16, host: &'static Host) -> *mut c_char {
  let _ = HOST.set(host);
  let start = || -> Result<()> {
    let file = std::env::var_os("APPS_DEVTOOLS_MCP_FILE");
    let saved = file
      .as_ref()
      .and_then(|file| std::fs::read_to_string(file).ok())
      .and_then(|text| {
        let mut parts = text.split_whitespace();
        let (port, token) = (parts.next()?.parse().ok()?, parts.next()?.to_owned());
        Some((port, token, parts.next()?.parse().ok()?))
      });
    let now = || {
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
    };
    let fresh = saved.is_none();
    let (port, token, first) = saved.unwrap_or_else(|| {
      let random = std::collections::hash_map::RandomState::new();
      let token = format!("{:016x}{:016x}", random.hash_one(1), random.hash_one(2));
      (port, token, now())
    });
    // Console numbers count from 1000 for each millisecond since the first start, so the numbers of a new
    // start come after the old ones and `since` stays right.
    let base = now().saturating_sub(first) * 1000;
    *lock(&LOGS) = (VecDeque::new(), base, base);
    let listener = TcpListener::bind(("127.0.0.1", port))
      .with_context(|| format!("Cannot start the devtools MCP server on port {port}"))?;
    let port = listener.local_addr()?.port();
    if let Some(file) = file.filter(|_| fresh) {
      let mut options = std::fs::OpenOptions::new();
      #[cfg(unix)]
      std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
      let mut saved = options.write(true).create(true).truncate(true).open(file)?;
      saved.write_all(format!("{port} {token} {first}").as_bytes())?;
    }
    let url = format!("http://127.0.0.1:{port}/{token}");
    let _ = TOKEN.set(token);
    let (main, calls) = mpsc::channel();
    MAIN_CHANNEL.with(|channel| channel.set(calls)).ok();
    let _ = MAIN.set(main);
    std::thread::Builder::new()
      .name("apps-mcp".into())
      .spawn(move || {
        for (id, stream) in (0u64..).zip(listener.incoming().flatten()) {
          let Ok(copy) = stream.try_clone() else {
            continue;
          };
          let mut strangers = lock(&STRANGERS);
          if strangers.len() >= 64
            && let Some((_, mut old)) = strangers.pop_front()
          {
            let _ = old.set_write_timeout(Some(Duration::from_millis(100)));
            let text = b"Too many connections";
            let _ = respond(
              &mut old,
              "503 Service Unavailable",
              "text/plain",
              text,
              true,
              false,
            );
            let _ = old.shutdown(std::net::Shutdown::Both);
          }
          strangers.push_back((id, copy));
          drop(strangers);
          let spawned = std::thread::Builder::new()
            .name("apps-mcp-client".into())
            .spawn(move || {
              let mut known = false;
              let _ = serve(stream, id, &mut known);
              if known {
                CLIENTS.fetch_sub(1, Ordering::AcqRel);
              }
              lock(&STRANGERS).retain(|(other, _)| *other != id);
            });
          if spawned.is_err() {
            lock(&STRANGERS).retain(|(other, _)| *other != id);
          }
        }
      })?;
    println!("apps: devtools MCP server at {url}");
    Ok(())
  };
  match start() {
    Ok(()) => std::ptr::null_mut(),
    Err(error) => CString::new(format!("{error:#}"))
      .unwrap_or_default()
      .into_raw(),
  }
}

#[unsafe(no_mangle)]
pub extern "C" fn apps_devtools_mcp_install(key: u64) {
  let (sender, calls) = mpsc::channel();
  lock(&PAGES).insert(key, sender);
  CHANNEL.with(|channel| channel.set((calls, key))).ok();
  if MAIN_CHANNEL.with(|channel| channel.get().is_some()) {
    ONE_THREAD.store(true, Ordering::Release);
  }
}

#[unsafe(no_mangle)]
pub extern "C" fn apps_devtools_mcp_uninstall() {
  if let Some(key) = CHANNEL.with(|channel| channel.get().map(|(_, key)| *key)) {
    lock(&PAGES).remove(&key);
  }
}

fn respond(
  stream: &mut TcpStream,
  status: &str,
  kind: &str,
  body: &[u8],
  close: bool,
  // `/mcp` takes only POST, the other paths GET and POST.
  mcp: bool,
) -> Result<()> {
  let head = format!(
    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{}{}\r\n",
    body.len(),
    match (status.starts_with("405"), mcp) {
      (true, true) => "Allow: POST\r\n",
      (true, false) => "Allow: GET, POST\r\n",
      _ => "",
    },
    if close { "Connection: close\r\n" } else { "" }
  );
  let mut parts = [IoSlice::new(head.as_bytes()), IoSlice::new(body)];
  let mut parts = &mut parts[..];
  while !parts.is_empty() {
    let written = stream.write_vectored(parts)?;
    ensure!(written > 0, "The client closed the connection");
    IoSlice::advance_slices(&mut parts, written);
  }
  Ok(())
}

// A connection that must end its reads by a deadline and within a count of bytes.
struct Head(TcpStream, Option<(Instant, usize)>);

impl Read for Head {
  fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
    let Some((deadline, bytes)) = &mut self.1 else {
      return self.0.read(buffer);
    };
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
      return Err(std::io::ErrorKind::TimedOut.into());
    }
    if *bytes == 0 {
      return Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "Request head is too large",
      ));
    }
    self.0.set_read_timeout(Some(left))?;
    let len = buffer.len().min(*bytes);
    let read = self.0.read(&mut buffer[..len])?;
    *bytes -= read;
    Ok(read)
  }
}

fn serve(mut stream: TcpStream, id: u64, known: &mut bool) -> Result<()> {
  const LIMIT: usize = 64 << 20;
  stream.set_nodelay(true)?;
  stream.set_write_timeout(Some(Duration::from_secs(60)))?;
  let token = TOKEN.get().map_or("", String::as_str);
  // Without the token, the whole request head must come within 3 seconds of the accept, and in 64 KB.
  let mut reader = BufReader::new(Head(
    stream.try_clone()?,
    Some((Instant::now() + Duration::from_secs(3), 64 << 10)),
  ));
  let local = |host: &str| {
    let host = host
      .rsplit_once(':')
      .filter(|(_, port)| port.bytes().all(|byte| byte.is_ascii_digit()));
    matches!(
      host.map_or("", |(host, _)| host),
      "127.0.0.1" | "localhost" | "[::1]"
    )
  };
  loop {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
      return Ok(());
    }
    if line.trim().is_empty() {
      continue;
    }
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (mut length, mut chunked, mut bad) = (0usize, false, false);
    let (mut allowed, mut close, mut expect) = (true, false, false);
    loop {
      let mut header = String::new();
      if reader.read_line(&mut header)? == 0 {
        return Ok(());
      }
      let header = header.trim_end();
      if header.is_empty() {
        break;
      }
      let Some((name, value)) = header.split_once(':') else {
        continue;
      };
      let value = value.trim();
      match name.trim().to_ascii_lowercase().as_str() {
        "content-length" => match value.parse() {
          Ok(value) => length = value,
          Err(_) => bad = true,
        },
        "transfer-encoding" => match value.eq_ignore_ascii_case("chunked") {
          true => chunked = true,
          false => bad = true,
        },
        // Web pages can reach localhost, so the host must be local. A browser names the page's origin
        // with every POST, and tool clients send none, so a request with an origin is from a page:
        // also a page of another local server, which must not call tools either.
        "host" => allowed &= local(value),
        "origin" => allowed = false,
        "connection" => close = value.eq_ignore_ascii_case("close"),
        "expect" => expect = value.eq_ignore_ascii_case("100-continue"),
        _ => {}
      }
    }
    let path = match path
      .split('?')
      .next()
      .and_then(|path| path.strip_prefix('/')?.strip_prefix(token))
    {
      Some("") if allowed => "/",
      Some(path) if allowed && path.starts_with('/') => path,
      _ => {
        let text = b"Only local clients with the URL that the app printed may connect";
        return respond(
          &mut stream,
          "403 Forbidden",
          "text/plain",
          text,
          true,
          false,
        );
      }
    };
    if !*known {
      if CLIENTS.fetch_add(1, Ordering::AcqRel) >= 16 {
        CLIENTS.fetch_sub(1, Ordering::AcqRel);
        let text = b"Too many connections";
        return respond(
          &mut stream,
          "503 Service Unavailable",
          "text/plain",
          text,
          true,
          false,
        );
      }
      lock(&STRANGERS).retain(|(other, _)| *other != id);
      *known = true;
      reader.get_mut().1 = None;
      stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    }
    if bad || length > LIMIT {
      let (status, text) = match bad {
        true => (
          "400 Bad Request",
          "Invalid Content-Length or Transfer-Encoding",
        ),
        false => ("413 Content Too Large", "Request is too large"),
      };
      return respond(
        &mut stream,
        status,
        "text/plain",
        text.as_bytes(),
        true,
        false,
      );
    }
    if expect {
      stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = Vec::new();
    let read = if chunked {
      (|| -> Result<()> {
        loop {
          let mut size = String::new();
          ensure!(reader.read_line(&mut size)? > 0, "Unexpected end of body");
          let size = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16)?;
          if size == 0 {
            break;
          }
          ensure!(body.len() + size <= LIMIT, "Request is too large");
          let start = body.len();
          body.resize(start + size, 0);
          reader.read_exact(&mut body[start..])?;
          let mut end = String::new();
          reader.read_line(&mut end)?;
          ensure!(end.trim().is_empty(), "Invalid chunk");
        }
        loop {
          let mut trailer = String::new();
          if reader.read_line(&mut trailer)? == 0 || trailer.trim().is_empty() {
            return Ok(());
          }
        }
      })()
    } else {
      body.resize(length, 0);
      reader.read_exact(&mut body).map_err(Into::into)
    };
    if let Err(error) = read {
      return respond(
        &mut stream,
        "400 Bad Request",
        "text/plain",
        format!("{error:#}").as_bytes(),
        true,
        false,
      );
    }
    let tool = path.strip_prefix('/').filter(|tool| {
      tools()
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["name"] == *tool)
    });
    if body.iter().all(u8::is_ascii_whitespace) {
      body = b"{}".to_vec();
    }
    let (status, kind, response) = match (method, path, tool) {
      ("GET", "/", _) => ("200 OK", "text/plain; charset=utf-8", help().into_bytes()),
      ("POST", "/mcp", _) => match serde_json::from_slice::<Value>(&body) {
        Ok(request) => match rpc(&request) {
          Some(response) => (
            "200 OK",
            "application/json",
            response.to_string().into_bytes(),
          ),
          None => ("202 Accepted", "text/plain", Vec::new()),
        },
        Err(error) => (
          "400 Bad Request",
          "application/json",
          json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":error.to_string()}})
            .to_string()
            .into_bytes(),
        ),
      },
      // No server-sent event stream: MCP clients expect 405 for GET.
      (_, "/mcp", _) => ("405 Method Not Allowed", "text/plain", Vec::new()),
      ("POST", _, Some(tool)) => match serde_json::from_slice::<Value>(&body)
        .map_err(anyhow::Error::from)
        .and_then(|args| call(tool, args))
      {
        Ok(Answer {
          image: Some(image), ..
        }) => ("200 OK", "image/png", image),
        Ok(Answer {
          value: Value::String(text),
          ..
        }) => ("200 OK", "text/plain; charset=utf-8", text.into_bytes()),
        Ok(Answer { value, .. }) => ("200 OK", "application/json", value.to_string().into_bytes()),
        Err(error) => (
          "400 Bad Request",
          "text/plain; charset=utf-8",
          format!("{error:#}").into_bytes(),
        ),
      },
      ("GET" | "POST", ..) => (
        "404 Not Found",
        "text/plain",
        b"Not found. GET <URL>/ lists the tools".to_vec(),
      ),
      _ => ("405 Method Not Allowed", "text/plain", Vec::new()),
    };
    respond(&mut stream, status, kind, &response, close, path == "/mcp")?;
    if close {
      return Ok(());
    }
  }
}

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn rpc(request: &Value) -> Option<Value> {
  // Responses and notifications from the client get no answer.
  let method = request.get("method")?.as_str()?;
  let id = request.get("id")?.clone();
  let params = &request["params"];
  let result = match method {
    "initialize" => json!({
        "protocolVersion": VERSIONS.iter().find(|version| params["protocolVersion"] == **version).unwrap_or(&VERSIONS[0]),
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "apps-devtools", "version": env!("CARGO_PKG_VERSION")},
        "instructions": "Debug the running app. Tools without `window` target the main process; pass a window id from `windows` for a page. Lines and columns are 1-based and refer to source files.",
    }),
    "ping" => json!({}),
    "tools/list" => json!({"tools": tools()}),
    "tools/call" => match call(
      params["name"].as_str().unwrap_or(""),
      params["arguments"].clone(),
    ) {
      Ok(Answer {
        value,
        image: Some(image),
      }) => json!({"content": [
          {"type": "image", "data": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, image), "mimeType": "image/png"},
          {"type": "text", "text": value},
      ]}),
      Ok(Answer {
        value: Value::String(text),
        ..
      }) => json!({"content": [{"type": "text", "text": text}]}),
      Ok(Answer { value, .. }) => {
        json!({"content": [{"type": "text", "text": value.to_string()}]})
      }
      Err(error) => {
        json!({"content": [{"type": "text", "text": format!("{error:#}")}], "isError": true})
      }
    },
    method => {
      return Some(
        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":format!("Unknown method: {method}")}}),
      );
    }
  };
  Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn call(tool: &str, args: Value) -> Result<Answer> {
  match tool {
    "console" => return console(&args).map(Answer::from),
    "windows" => return windows(&args),
    "profile" => return profile(&args),
    "wait" => {
      let timeout = Duration::from_millis(args["timeout"].as_u64().unwrap_or(5000).min(60_000));
      let started = Instant::now();
      while route("wait", args.clone())?.value != "true" {
        ensure!(
          started.elapsed() < timeout,
          "The condition is still false after {} ms",
          timeout.as_millis()
        );
        std::thread::sleep(Duration::from_millis(50));
      }
      return Ok(Value::from("Done").into());
    }
    "navigate" => {
      let window = args["window"].as_u64().context("Expected a window id")?;
      let load = match args["url"].as_str() {
        Some(url) => format!("c.loadURL({})", json!(url)),
        None => "new Promise((ok,no)=>{const done=()=>{c.off('did-fail-load',fail);ok()},fail=(e,code,text)=>{c.off('did-finish-load',done);no(text)};c.once('did-finish-load',done);c.once('did-fail-load',fail);c.reload()})".into(),
      };
      let expression = format!(
        "(async()=>{{const w=__apps.BrowserWindow.fromId({window});if(!w)throw 'No window {window}';const c=w.webContents;await {load};return c.getURL()}})()"
      );
      return dispatch("evaluate", json!({"expression": expression}), None);
    }
    _ => {}
  }
  route(tool, args)
}

// Sends a call to the thread of its context.
fn route(tool: &str, mut args: Value) -> Result<Answer> {
  let main_wait = tool == "wait" && args["selector"].is_null();
  if (tool == "evaluate" || tool == "debugger" || main_wait) && args["window"].is_null() {
    // While only pages are paused, evaluate and the stepping actions follow the paused context.
    let follow = tool == "evaluate"
      || matches!(
        args["action"].as_str(),
        Some("state" | "resume" | "step_over" | "step_into" | "step_out")
      );
    let pauses = lock(&PAUSES);
    let page = pauses
      .iter()
      .all(|pause| pause.role != Role::Main)
      .then(|| {
        pauses.iter().find_map(|pause| match pause.role {
          Role::Preload(id) => Some((id, true)),
          Role::Renderer(id) => Some((id, false)),
          Role::Main => None,
        })
      })
      .flatten()
      .filter(|_| follow);
    drop(pauses);
    let Some((window, preload)) = page else {
      return dispatch(tool, args, None);
    };
    args["window"] = window.into();
    args["preload"] = preload.into();
  }
  let pages = lock(&PAGES);
  let key = match args["window"].as_u64() {
    // Key 0 is a page thread that serves every window.
    Some(_) if pages.contains_key(&0) => 0,
    Some(window) if pages.contains_key(&window) => window,
    Some(window) => bail!("No window {window}"),
    None if !args["window"].is_null() => bail!("No window {}", args["window"]),
    None => *pages.keys().next().context("The app has no windows")?,
  };
  drop(pages);
  dispatch(tool, args, Some(key))
}

fn windows(args: &Value) -> Result<Answer> {
  let keys: Vec<u64> = lock(&PAGES).keys().copied().collect();
  let posted: Vec<_> = keys
    .into_iter()
    .map(|key| (key, post("windows", args.clone(), Some(key))))
    .collect();
  let started = Instant::now();
  let (mut list, mut failed) = (Vec::new(), None);
  for (key, posted) in posted {
    let timeout = Duration::from_secs(2).saturating_sub(started.elapsed());
    match posted.and_then(|posted| wait(posted, timeout)) {
      Ok(Answer {
        value: Value::Array(windows),
        ..
      }) => list.extend(windows),
      Ok(_) => {}
      // A busy or paused page still shows up, without its details.
      Err(error) if key != 0 => list.push(json!({"id": key, "error": format!("{error:#}")})),
      Err(error) => failed = Some(error),
    }
  }
  if let Some(error) = failed.filter(|_| list.is_empty()) {
    return Err(error);
  }
  list.sort_by_key(|window| window["id"].as_u64());
  Ok(Value::from(list).into())
}

fn dispatch(tool: &str, args: Value, key: Option<u64>) -> Result<Answer> {
  wait(post(tool, args, key)?, Duration::from_secs(30))
}

fn post(tool: &str, args: Value, key: Option<u64>) -> Result<Posted> {
  let (reply, result) = mpsc::channel();
  let seq = PAUSE_SEQ.load(Ordering::Acquire);
  let sender = match key {
    None => MAIN.get().context("The app has quit")?.clone(),
    Some(key) => lock(&PAGES)
      .get(&key)
      .cloned()
      .context("The window is closed")?,
  };
  sender
    .send(Call {
      tool: tool.into(),
      args,
      reply,
    })
    .map_err(|_| anyhow!("The app has quit"))?;
  (host().wake)(key.unwrap_or(u64::MAX));
  let thread = key.or_else(|| ONE_THREAD.load(Ordering::Acquire).then_some(0));
  Ok(Posted {
    result,
    thread,
    seq,
  })
}

fn wait(posted: Posted, timeout: Duration) -> Result<Answer> {
  let started = Instant::now();
  loop {
    match posted.result.recv_timeout(Duration::from_millis(100)) {
      Ok(value) => return value,
      Err(mpsc::RecvTimeoutError::Disconnected) => bail!("The app has quit"),
      Err(_) if started.elapsed() > timeout => {
        bail!(
          "No answer after {} seconds. The app may be busy, or its window hidden",
          timeout.as_secs_f32().round()
        )
      }
      Err(_) => {
        // This call itself may have hit a breakpoint, and then only the debugger tool can answer.
        let at = lock(&PAUSES)
          .iter()
          .find(|pause| pause.seq > posted.seq && pause.thread == posted.thread)
          .map(|pause| pause.at.clone());
        if let Some(at) = at {
          if let Ok(value) = posted.result.try_recv() {
            return value;
          }
          bail!(
            "The app paused in the debugger at {at}. Use the debugger tool to inspect or resume it"
          );
        }
      }
    }
  }
}

const TOOLS: &str = r#"[
  {"name": "windows", "description": "Lists the open windows with their ids, titles, URLs and bounds.", "inputSchema": {"type": "object", "properties": {}}},
  {"name": "evaluate", "description": "Runs JavaScript in the main process or a page and returns the result. Promises are awaited. While the debugger is paused in that context, it runs in the selected call frame.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. Omit for the main process."},
    "preload": {"type": "boolean", "description": "Use the preload context of the window."},
    "expression": {"type": "string"},
    "frame": {"type": "integer", "description": "Call frame index while paused. Default 0."}
  }, "required": ["expression"]}},
  {"name": "screenshot", "description": "Captures a window, or one element of it, as PNG.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. Defaults to the first window."},
    "selector": {"type": "string", "description": "CSS selector of the element to crop to."},
    "device_pixels": {"type": "boolean", "description": "Keep device pixels instead of CSS pixels."}
  }}},
  {"name": "dom", "description": "Returns the HTML of the page or of the first element that matches a selector, with its bounding box and computed styles.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. Defaults to the first window."},
    "selector": {"type": "string"},
    "styles": {"description": "true for all computed styles, or a list of property names.", "anyOf": [{"type": "boolean"}, {"type": "array", "items": {"type": "string"}}]},
    "max_length": {"type": "integer", "description": "Maximum HTML length. Default 20000."},
    "rules": {"type": "boolean", "description": "Also list the CSS rules that match the element, in sheet order, with the at-rules around them, and its style attribute."}
  }}},
  {"name": "wait", "description": "Waits until an element matches a selector in a page, or a JavaScript condition is true. Promises are awaited.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. A selector defaults to the first window, an expression to the main process."},
    "preload": {"type": "boolean", "description": "Use the preload context of the window."},
    "selector": {"type": "string"},
    "expression": {"type": "string"},
    "timeout": {"type": "integer", "description": "Milliseconds, at most 60000. Default 5000."}
  }}},
  {"name": "navigate", "description": "Loads a URL in a window, or reloads its page, and answers the URL when the page has loaded. Uses the main process JavaScript.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`."},
    "url": {"type": "string", "description": "An apps:, file: or data:text/html URL. Omit to reload."}
  }, "required": ["window"]}},
  {"name": "input", "description": "Sends real mouse and keyboard input to a window: click, move, press, pressed_move and release for a paced drag, drag (from x, y to to_x, to_y), drop (paths dragged from another app, from x, y to to_x, to_y, canceled with leave), scroll, key (for example `enter`, `cmd-a`, `shift-tab`) or type (text into the focused element).", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. Defaults to the first window."},
    "action": {"type": "string", "enum": ["click", "move", "press", "pressed_move", "release", "drag", "drop", "scroll", "key", "type"]},
    "selector": {"type": "string", "description": "Element to point at. Its center is used."},
    "x": {"type": "number"},
    "y": {"type": "number"},
    "button": {"type": "string", "enum": ["left", "right", "middle"]},
    "count": {"type": "integer", "description": "Click count. 2 is a double click."},
    "key": {"type": "string"},
    "text": {"type": "string"},
    "to_x": {"type": "number"},
    "to_y": {"type": "number"},
    "paths": {"type": "array", "items": {"type": "string"}, "description": "Files that a drop action carries."},
    "leave": {"type": "boolean", "description": "A drop action leaves the window instead of dropping."},
    "hold": {"type": "boolean", "description": "A drop action stays over the window, to look at the page during the drag."},
    "delta_x": {"type": "number"},
    "delta_y": {"type": "number"},
    "lines": {"type": "boolean", "description": "Scroll deltas are mouse wheel lines instead of trackpad pixels."},
    "phase": {"type": "string", "enum": ["began", "changed", "ended", "momentum", "momentum_ended"], "description": "Where a trackpad scroll is in its gesture. With it, the scroll reaches its offset over the next frames. Without it, the box bounces back 100 ms after the last scroll."}
  }, "required": ["action"]}},
  {"name": "console", "description": "Returns console messages and uncaught errors from all contexts. Each message starts with its number. Without `since`, it gives the messages after the last call without `since`.", "inputSchema": {"type": "object", "properties": {
    "since": {"type": "integer", "description": "Give only the messages after this number, and leave the messages of the calls without `since` as they are. Use it when more clients read the console."}
  }}},
  {"name": "memory", "description": "Reports process memory, the JavaScript heap and DOM sizes. Can collect garbage first or write a heap snapshot.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. Defaults to the first window."},
    "gc": {"type": "boolean", "description": "Run a full garbage collection first."},
    "snapshot": {"type": "boolean", "description": "Write a Web Inspector heap snapshot file and summarize it by class."}
  }}},
  {"name": "profile", "description": "Profiles JavaScript (sampling, all contexts), frame times of each window and process CPU. Pass `duration`, or `action` start and later stop.", "inputSchema": {"type": "object", "properties": {
    "action": {"type": "string", "enum": ["start", "stop"]},
    "duration": {"type": "integer", "description": "Milliseconds to profile, at most 60000."}
  }}},
  {"name": "debugger", "description": "JavaScript debugger. Actions: break (set a breakpoint at url and line), clear (remove breakpoint id, or all), pause, resume, step_over, step_into, step_out, state (call stack and variables when paused), exceptions (pause on `none`, `uncaught` or `all`). Once used, `debugger` statements in that context pause too. Use evaluate to read values in a paused frame.", "inputSchema": {"type": "object", "properties": {
    "window": {"type": "integer", "description": "Window id from `windows`. Omit for the main process."},
    "preload": {"type": "boolean", "description": "Use the preload context of the window."},
    "action": {"type": "string", "enum": ["break", "clear", "pause", "resume", "step_over", "step_into", "step_out", "state", "exceptions"]},
    "url": {"type": "string", "description": "Source file path or script URL."},
    "line": {"type": "integer"},
    "column": {"type": "integer"},
    "condition": {"type": "string", "description": "JavaScript condition for the breakpoint."},
    "id": {"type": "string", "description": "Breakpoint id for clear."},
    "frame": {"type": "integer", "description": "Call frame whose variables `state` lists. Default 0."},
    "state": {"type": "string", "enum": ["none", "uncaught", "all"]}
  }, "required": ["action"]}}
]"#;

fn tools() -> &'static Value {
  static PARSED: OnceLock<Value> = OnceLock::new();
  PARSED.get_or_init(|| serde_json::from_str(TOOLS).unwrap())
}

fn help() -> String {
  let mut text = String::from(
    "apps devtools. POST <URL>/<tool> with JSON arguments, where <URL> is the one that the app printed. The answer is text, JSON or PNG.\nMCP clients use POST <URL>/mcp.\n",
  );
  for tool in tools().as_array().unwrap() {
    text += &format!(
      "\n{}: {}\n",
      tool["name"].as_str().unwrap(),
      tool["description"].as_str().unwrap()
    );
    for (name, schema) in tool["inputSchema"]["properties"].as_object().unwrap() {
      let kind = schema["enum"].as_array().map(|values| {
        values
          .iter()
          .map(|value| value.as_str().unwrap())
          .collect::<Vec<_>>()
          .join("|")
      });
      let kind =
        kind.unwrap_or_else(|| schema["type"].as_str().unwrap_or("boolean|string[]").into());
      text += &format!(
        "  {name} ({kind}){}\n",
        schema["description"]
          .as_str()
          .map(|text| format!(": {text}"))
          .unwrap_or_default()
      );
    }
  }
  text
}

fn next(wait: bool) -> Option<Call> {
  let take = |calls: &mpsc::Receiver<Call>| {
    if wait {
      calls.recv_timeout(Duration::from_millis(50)).ok()
    } else {
      calls.try_recv().ok()
    }
  };
  CHANNEL
    .with(|channel| channel.get().and_then(|(calls, _)| take(calls)))
    .or_else(|| MAIN_CHANNEL.with(|channel| channel.get().and_then(take)))
}

fn settle_step() {
  if STATE.with_borrow(|state| state.paused.is_none())
    && let Some(reply) = STATE.with_borrow_mut(|state| state.stepping.take())
  {
    let _ = reply.send(Ok(
      Value::from("Resumed. The code finished without pausing again.").into(),
    ));
  }
}

#[unsafe(no_mangle)]
pub extern "C" fn apps_devtools_mcp_poll(app: *mut c_void) -> bool {
  if app.is_null() && !MAIN_CHANNEL.with(|channel| channel.get().is_some()) {
    return false;
  }
  pump();
  settle_step();
  let mut ran = false;
  while let Some(call) = if app.is_null() {
    MAIN_CHANNEL.with(|channel| channel.get()?.try_recv().ok())
  } else {
    next(false)
  } {
    ran = true;
    run(call, app);
  }
  ran
}

/// # Safety
/// `logs` is a JSON array of `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn apps_devtools_mcp_logs(logs: *const u8, len: usize) {
  let Ok(logs) =
    serde_json::from_slice::<Vec<Value>>(unsafe { std::slice::from_raw_parts(logs, len) })
  else {
    return;
  };
  let mut state = lock(&LOGS);
  for log in logs {
    let text = if log["type"] == "error" {
      format!("[error] {}", log["message"].as_str().unwrap_or(""))
    } else {
      let context = match &log["params"]["context"] {
        Value::String(role) => role.clone(),
        Value::Object(role) => role
          .iter()
          .map(|(role, id)| format!("{role} {id}"))
          .collect::<Vec<_>>()
          .join(", "),
        _ => String::new(),
      };
      let level = log["params"]["type"].as_str().unwrap_or("log");
      format!(
        "[{level}] {context}: {}",
        log["params"]["text"].as_str().unwrap_or("")
      )
    };
    if state.0.len() == 1000 {
      state.0.pop_front();
    }
    state.1 += 1;
    let number = state.1;
    state.0.push_back(format!("{number} {text}"));
  }
}

#[unsafe(no_mangle)]
pub extern "C" fn apps_devtools_mcp_profiling() -> bool {
  FRAMES.with_borrow(Option::is_some)
}

#[unsafe(no_mangle)]
pub extern "C" fn apps_devtools_mcp_frame(window: u64, nanos: u64) {
  FRAMES.with_borrow_mut(|frames| {
    if let Some(frames) = frames {
      frames.push((window, Duration::from_nanos(nanos)));
    }
  });
}

/// # Safety
/// Runs while JSC is paused in `ctx`, and dispatches protocol messages until JSC sets `done`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn apps_devtools_mcp_paused(ctx: usize, done: *mut bool) {
  pump();
  let thread = CHANNEL.with(|channel| channel.get().map(|(_, key)| *key));
  if thread.is_none() && !MAIN_CHANNEL.with(|channel| channel.get().is_some()) {
    let _ = send(ctx, "Debugger.resume", json!({}));
    return;
  }
  if let Some(reply) = STATE.with_borrow_mut(|state| state.stepping.take()) {
    let _ = reply.send(state(&json!({})).map(Answer::from));
  }
  let at = STATE.with_borrow(|state| {
    let (_, paused) = state.paused.as_ref()?;
    let frame = &paused["callFrames"][0];
    Some(format!(
      "{} in {} ({})",
      location(state, &frame["location"]),
      name(frame),
      paused["reason"].as_str().unwrap_or("pause")
    ))
  });
  let role = contexts()
    .into_iter()
    .find_map(|(found, role)| (found == ctx).then_some(role))
    .unwrap_or(Role::Main);
  let seq = PAUSE_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
  lock(&PAUSES).push(Pause {
    seq,
    thread,
    role,
    at: at.unwrap_or_else(|| "a statement".into()),
  });
  // JSC sets `done` while a dispatched message runs, so read it again each time.
  while !unsafe { std::ptr::read_volatile(done) } {
    if let Some(call) = next(true) {
      run(call, std::ptr::null_mut());
    }
    pump();
  }
  lock(&PAUSES).retain(|pause| pause.seq != seq);
  STATE.with_borrow_mut(|state| state.paused = None);
}

fn run(Call { tool, args, reply }: Call, app: *mut c_void) {
  let result = match tool.as_str() {
    "windows" | "screenshot" | "input" | "memory" if app.is_null() => Err(anyhow!(PAUSED)),
    "windows" => {
      desktop(app, "windows", &args, reply.clone());
      Ok(None)
    }
    "evaluate" => evaluate(&args, &reply),
    "wait" => (|| {
      let mut args = args.clone();
      let check = match (args["selector"].as_str(), args["expression"].as_str()) {
        (Some(selector), None) => format!("!!document.querySelector({})", json!(selector)),
        (None, Some(expression)) => format!("Promise.resolve({expression}\n).then(Boolean)"),
        _ => bail!("Pass a selector or an expression"),
      };
      if args["selector"].is_string() {
        args["window"] = window(&args)?.into();
      }
      args["expression"] = check.into();
      evaluate(&args, &reply)
    })(),
    "screenshot" => screenshot(&args, app, &reply),
    "dom" => dom(&args).map(Some),
    "input" => input(&args, app, &reply),
    "memory" => memory(&args, app, &reply),
    "profile" => profile_thread(&args).map(Some),
    "debugger" => debugger(&args, &reply),
    _ => Err(anyhow!("Unknown tool: {tool}")),
  };
  match result {
    Ok(Some(value)) => drop(reply.send(Ok(value.into()))),
    Ok(None) => {}
    Err(error) => drop(reply.send(Err(error))),
  }
}

fn host() -> &'static Host {
  HOST.get().expect("The devtools MCP server is not started")
}

fn desktop(app: *mut c_void, op: &str, args: &Value, reply: Reply) {
  extern "C" fn done(
    reply: *mut c_void,
    ok: bool,
    data: *const u8,
    len: usize,
    image: *const u8,
    image_len: usize,
  ) {
    let reply = unsafe { Box::from_raw(reply.cast::<Reply>()) };
    let data = unsafe { std::slice::from_raw_parts(data, len) };
    let _ = reply.send(if ok {
      serde_json::from_slice(data)
        .map(|value| Answer {
          value,
          image: (!image.is_null())
            .then(|| unsafe { std::slice::from_raw_parts(image, image_len) }.to_vec()),
        })
        .map_err(Into::into)
    } else {
      Err(anyhow!("{}", String::from_utf8_lossy(data)))
    });
  }
  let args = args.to_string();
  let reply = Box::into_raw(Box::new(reply)).cast();
  (host().call)(
    app,
    op.as_ptr(),
    op.len(),
    args.as_ptr(),
    args.len(),
    reply,
    done,
  );
}

fn desktop_now(app: *mut c_void, op: &str, args: &Value) -> Result<Value> {
  let (reply, result) = mpsc::channel();
  desktop(app, op, args, reply);
  result
    .try_recv()
    .with_context(|| format!("{op} did not answer"))?
    .map(|answer| answer.value)
}

fn contexts() -> Vec<(usize, Role)> {
  extern "C" fn push(list: *mut c_void, ctx: usize, role: u32, id: u64) {
    let list = unsafe { &mut *list.cast::<Vec<(usize, Role)>>() };
    list.push((
      ctx,
      match role {
        0 => Role::Main,
        1 => Role::Preload(id),
        _ => Role::Renderer(id),
      },
    ));
  }
  let mut list = Vec::new();
  (host().contexts)((&raw mut list).cast(), push);
  list
}

fn context(role: Role) -> Option<usize> {
  contexts()
    .into_iter()
    .find_map(|(ctx, found)| (found == role).then_some(ctx))
}

fn inspector_messages() -> Vec<(usize, Value)> {
  extern "C" fn push(list: *mut c_void, ctx: usize, message: *const u8, len: usize) {
    let list = unsafe { &mut *list.cast::<Vec<(usize, Value)>>() };
    let message = unsafe { std::slice::from_raw_parts(message, len) };
    if let Ok(message) = serde_json::from_slice(message) {
      list.push((ctx, message));
    }
  }
  let mut list = Vec::new();
  (host().messages)((&raw mut list).cast(), push);
  list
}

fn connect_inspector(ctx: usize) -> Result<bool> {
  match (host().connect)(ctx) {
    0 => Ok(false),
    1 => Ok(true),
    _ => {
      bail!("Cannot inspect the JavaScript context. It closed, or JavaScriptCore has no inspector")
    }
  }
}

fn inspect(ctx: usize, message: &str) -> Result<()> {
  ensure!(
    (host().inspect)(ctx, message.as_ptr(), message.len()),
    "The JavaScript context is closed"
  );
  Ok(())
}

fn pump() {
  for (ctx, mut message) in inspector_messages() {
    if let Some(id) = message["id"].as_u64() {
      let result = match message.get("error") {
        Some(error) => Err(
          error["message"]
            .as_str()
            .unwrap_or("Inspector error")
            .to_owned(),
        ),
        None => Ok(message["result"].take()),
      };
      match STATE.with_borrow_mut(|state| state.waiting.remove(&id)) {
        Some((_, done)) => done(result.map_err(anyhow::Error::msg)),
        None => STATE.with_borrow_mut(|state| {
          if let Some(slot) = state.responses.get_mut(&id) {
            *slot = Some(result);
          }
        }),
      }
      continue;
    }
    let method = match message["method"].take() {
      Value::String(method) => method,
      _ => continue,
    };
    let params = &mut message["params"];
    STATE.with_borrow_mut(|state| match method.as_str() {
      "Debugger.scriptParsed" => {
        let raw = params["sourceMapURL"].take();
        if let (Some(session), Some(id)) =
          (state.sessions.get_mut(&ctx), params["scriptId"].as_str())
        {
          let mut raw = match raw {
            Value::String(url) => url,
            _ => String::new(),
          };
          if raw.len() > 64 << 10 {
            raw = compact(&raw).unwrap_or_default();
          }
          session.scripts.insert(
            id.into(),
            Script {
              url: params["url"].as_str().unwrap_or("").into(),
              raw: RefCell::new(raw),
              map: OnceCell::new(),
            },
          );
        }
      }
      "Debugger.paused" => state.paused = Some((ctx, params.take())),
      "Debugger.resumed" => state.paused = None,
      "ScriptProfiler.trackingComplete" => state.samples.push((ctx, params["samples"].take())),
      _ => {}
    });
  }
  // Waiters for promises that never settle would stay forever.
  let expired: Vec<Waiter> = STATE.with_borrow_mut(|state| {
    if state.waiting.is_empty() {
      return Vec::new();
    }
    let old: Vec<u64> = state
      .waiting
      .iter()
      .filter(|(_, (since, _))| since.elapsed() > Duration::from_secs(120))
      .map(|(id, _)| *id)
      .collect();
    old
      .iter()
      .filter_map(|id| state.waiting.remove(id).map(|(_, done)| done))
      .collect()
  });
  for done in expired {
    done(Err(anyhow!("The promise did not settle")));
  }
}

fn send(ctx: usize, method: &str, params: Value) -> Result<u64> {
  if connect_inspector(ctx)? {
    STATE.with_borrow_mut(|state| state.sessions.remove(&ctx));
  }
  let id = STATE.with_borrow_mut(|state| {
    state.next += 1;
    state.next
  });
  inspect(
    ctx,
    &json!({"id": id, "method": method, "params": params}).to_string(),
  )?;
  Ok(id)
}

fn request(ctx: usize, method: &str, params: Value) -> Result<Value> {
  let id = send(ctx, method, params)?;
  STATE.with_borrow_mut(|state| state.responses.insert(id, None));
  pump();
  STATE
    .with_borrow_mut(|state| state.responses.remove(&id).flatten())
    .with_context(|| format!("{method} did not answer"))?
    .map_err(anyhow::Error::msg)
}

fn request_later(ctx: usize, method: &str, params: Value, done: Waiter) -> Result<()> {
  let id = send(ctx, method, params)?;
  STATE.with_borrow_mut(|state| state.waiting.insert(id, (Instant::now(), done)));
  pump();
  Ok(())
}

fn attach(ctx: usize) -> Result<()> {
  if !connect_inspector(ctx)? && STATE.with_borrow(|state| state.sessions.contains_key(&ctx)) {
    return Ok(());
  }
  STATE.with_borrow_mut(|state| state.sessions.insert(ctx, Session::default()));
  request(ctx, "Debugger.enable", json!({}))?;
  request(
    ctx,
    "Debugger.setBreakpointsActive",
    json!({"active": true}),
  )?;
  Ok(())
}

fn debug(ctx: usize) -> Result<()> {
  attach(ctx)?;
  STATE.with_borrow_mut(|state| {
    if let Some(session) = state.sessions.get_mut(&ctx) {
      session.debugging = true;
    }
  });
  request(
    ctx,
    "Debugger.setPauseOnDebuggerStatements",
    json!({"enabled": true}),
  )?;
  Ok(())
}

fn target(args: &Value) -> Result<usize> {
  let role = match args["window"].as_u64() {
    None => Role::Main,
    Some(id) if args["preload"] == true => Role::Preload(id),
    Some(id) => Role::Renderer(id),
  };
  context(role).with_context(|| format!("No JavaScript context for {role:?}"))
}

fn window(args: &Value) -> Result<u64> {
  match args["window"].as_u64() {
    Some(id) => Ok(id),
    None => contexts()
      .into_iter()
      .filter_map(|(_, role)| match role {
        Role::Renderer(id) => Some(id),
        _ => None,
      })
      .min()
      .context("The app has no pages"),
  }
}

fn page_value(window: u64, expression: &str) -> Result<Value> {
  let ctx =
    context(Role::Renderer(window)).with_context(|| format!("Window {window} has no page"))?;
  let response = request(
    ctx,
    "Runtime.evaluate",
    json!({"expression": expression, "returnByValue": true}),
  )?;
  let value = response["result"]["value"].clone();
  ensure!(
    response["wasThrown"] != true,
    "{}",
    response["result"]["description"]
      .as_str()
      .unwrap_or("Page script failed")
  );
  Ok(value)
}

fn evaluate(args: &Value, reply: &Reply) -> Result<Option<Value>> {
  let expression = args["expression"]
    .as_str()
    .context("Expected an expression")?;
  let ctx = target(args)?;
  let frame = STATE.with_borrow(|state| {
    let (_, data) = state.paused.as_ref().filter(|(paused, _)| *paused == ctx)?;
    data["callFrames"][args["frame"].as_u64().unwrap_or(0) as usize]["callFrameId"]
      .as_str()
      .map(str::to_owned)
  });
  let response = match frame {
    Some(frame) => request(
      ctx,
      "Debugger.evaluateOnCallFrame",
      json!({"callFrameId": frame, "expression": expression, "objectGroup": "mcp", "includeCommandLineAPI": true}),
    ),
    None => request(
      ctx,
      "Runtime.evaluate",
      json!({"expression": expression, "objectGroup": "mcp", "includeCommandLineAPI": true}),
    ),
  }?;
  let thrown = response["wasThrown"] == true;
  let object = &response["result"];
  let Some(id) = object["objectId"].as_str() else {
    let _ = request(
      ctx,
      "Runtime.releaseObjectGroup",
      json!({"objectGroup": "mcp"}),
    );
    let text = match object.get("value") {
      Some(Value::String(text)) => text.clone(),
      Some(value) => value.to_string(),
      None => object["description"].as_str().unwrap_or("undefined").into(),
    };
    ensure!(!thrown, "Uncaught {text}");
    return Ok(Some(text.into()));
  };
  let reply = reply.clone();
  request_later(
    ctx,
    "Runtime.callFunctionOn",
    json!({"objectId": id, "functionDeclaration": SHOW, "returnByValue": true, "awaitPromise": true}),
    Box::new(move |result| {
      let _ = request(
        ctx,
        "Runtime.releaseObjectGroup",
        json!({"objectGroup": "mcp"}),
      );
      let _ = reply.send(result.and_then(|response| {
        let text = response["result"]["value"]
          .as_str()
          .unwrap_or("undefined")
          .to_owned();
        ensure!(!thrown && response["wasThrown"] != true, "Uncaught {text}");
        Ok(Value::from(text).into())
      }));
    }),
  )?;
  Ok(None)
}

fn rect(window: u64, selector: &str) -> Result<[f64; 4]> {
  let value = page_value(
    window,
    &format!(
      "(()=>{{const r=document.querySelector({})?.getBoundingClientRect();return r&&[r.x,r.y,r.width,r.height]}})()",
      json!(selector)
    ),
  )?;
  serde_json::from_value(value)
    .ok()
    .with_context(|| format!("No element matches {selector}"))
}

fn screenshot(args: &Value, app: *mut c_void, reply: &Reply) -> Result<Option<Value>> {
  let mut args = args.clone();
  if let Some(selector) = args["selector"].as_str() {
    let window = window(&args)?;
    let [x, y, width, height] = rect(window, selector)?;
    args["window"] = window.into();
    args["crop"] = json!({"x": x, "y": y, "width": width, "height": height});
  }
  desktop(app, "screenshot", &args, reply.clone());
  Ok(None)
}

// The page script of `dom`. Nested rules match with their parent selector in place of `&`. Page JavaScript can't
// test container queries, so their rules have `checked: false`. `dom` finds no element in a shadow root, so
// the sheets are the ones of the document.
const DOM: &str = r#"(s,p,m)=>{const e=s?document.querySelector(s):document.documentElement;if(!e)return null;const r=e.getBoundingClientRect(),c=getComputedStyle(e),rules=[],walk=(list,at,up,open)=>{for(const x of list){let t=x.selectorText;if(t!==undefined){if(up)t=t.includes('&')?t.replaceAll('&',`:is(${up})`):`:is(${up}) ${t}`;try{if(e.matches(t))rules.push({selector:t,style:x.style.cssText,...at&&{at},...open&&{checked:false}})}catch{}if(x.cssRules.length)walk(x.cssRules,at,t,open);continue}if(!x.cssRules||x.media&&!matchMedia(x.conditionText).matches)continue;const kind=x.constructor.name;if(kind==='CSSSupportsRule'&&!CSS.supports(x.conditionText))continue;walk(x.cssRules,(at?at+' ':'')+x.cssText.split('{')[0].trim(),up,open||kind==='CSSContainerRule')}};if(m){for(const sheet of [...document.styleSheets,...document.adoptedStyleSheets])walk(sheet.cssRules,'','',false);if(e.getAttribute('style'))rules.push({selector:'style attribute',style:e.getAttribute('style')})}return{html:e.outerHTML,rect:[r.x,r.y,r.width,r.height],style:p===true?Object.fromEntries(Array.from(c,k=>[k,c.getPropertyValue(k)])):Object.fromEntries(p.map(k=>[k,c.getPropertyValue(k)])),rules:m?rules:undefined}}"#;

fn dom(args: &Value) -> Result<Value> {
  let window = window(args)?;
  let styles = match &args["styles"] {
    Value::Bool(true) => json!(true),
    Value::Array(names) => json!(names),
    _ => json!([]),
  };
  let mut value = page_value(
    window,
    &format!(
      "({DOM})({},{styles},{})",
      json!(args["selector"].as_str()),
      args["rules"] == true,
    ),
  )?;
  ensure!(
    !value.is_null(),
    "No element matches {}",
    args["selector"].as_str().unwrap_or("the document")
  );
  let limit = args["max_length"].as_u64().unwrap_or(20_000) as usize;
  if let Some(html) = value["html"].as_str()
    && html.len() > limit
  {
    let cut = html.floor_char_boundary(limit);
    value["html"] = format!("{}… ({} more bytes)", &html[..cut], html.len() - cut).into();
  }
  if value["style"]
    .as_object()
    .is_some_and(serde_json::Map::is_empty)
  {
    value.as_object_mut().unwrap().remove("style");
  }
  Ok(value)
}

fn input(args: &Value, app: *mut c_void, reply: &Reply) -> Result<Option<Value>> {
  let mut args = args.clone();
  if let Some(selector) = args["selector"].as_str() {
    let window = window(&args)?;
    let [x, y, width, height] = rect(window, selector)?;
    ensure!(width > 0. && height > 0., "{selector} has no size");
    args["window"] = window.into();
    args["x"] = (x + width / 2.).into();
    args["y"] = (y + height / 2.).into();
  } else {
    ensure!(
      args["x"].is_number() && args["y"].is_number()
        || matches!(args["action"].as_str(), Some("key" | "type")),
      "Pass a selector, or x and y"
    );
  }
  desktop(app, "input", &args, reply.clone());
  Ok(None)
}

fn console(args: &Value) -> Result<Value> {
  let mut logs = lock(&LOGS);
  let (list, last, read) = &mut *logs;
  let since = args["since"].as_u64().unwrap_or(*read);
  let start = list
    .len()
    .saturating_sub(last.saturating_sub(since) as usize);
  let text = list.range(start..).cloned().collect::<Vec<_>>().join("\n");
  if args["since"].is_null() {
    *read = *last;
  }
  Ok(if text.is_empty() {
    "No console messages.".into()
  } else {
    text.into()
  })
}

fn memory(args: &Value, app: *mut c_void, reply: &Reply) -> Result<Option<Value>> {
  let mut report = desktop_now(app, "memory", args)?;
  if let Some(types) = report["heap"]
    .as_object_mut()
    .and_then(|heap| heap.remove("objectTypeCounts"))
    && let Some(types) = types.as_object()
  {
    let mut types: Vec<_> = types
      .iter()
      .map(|(name, count)| (count.as_u64().unwrap_or(0), name))
      .collect();
    types.sort_unstable_by(|a, b| b.cmp(a));
    report["heap"]["topObjectTypes"] = types
      .into_iter()
      .take(20)
      .map(|(count, name)| json!([name, count]))
      .collect();
  }
  if args["snapshot"] != true {
    return Ok(Some(report));
  }
  let ctx = context(Role::Renderer(window(args)?)).context("No JavaScript context")?;
  let mut snapshot = request(ctx, "Heap.snapshot", json!({}))?;
  let Value::String(data) = snapshot["snapshotData"].take() else {
    bail!("Empty heap snapshot");
  };
  let path = std::env::temp_dir().join(format!(
    "apps-heap-{}-{}.json",
    std::process::id(),
    snapshot["timestamp"].as_f64().unwrap_or(0.) as u64
  ));
  // Writing and reading a big snapshot would stop the page, so another thread does it.
  let reply = reply.clone();
  std::thread::Builder::new()
        .name("apps-mcp-heap".into())
        .spawn(move || {
            let summary = (|| -> Result<Value> {
                std::fs::write(&path, &data)?;
                let invalid = || anyhow!("Invalid heap snapshot");
                let at = data.find("\"nodes\":").ok_or_else(invalid)? + 8;
                let stride = if data[..at].contains("\"GCDebugging\"") {
                    7
                } else {
                    4
                };
                let mut nodes =
                    serde_json::Deserializer::from_str(&data[at..]).into_iter::<Vec<u64>>();
                let list = nodes.next().ok_or_else(invalid)??;
                let rest = &data[at + nodes.byte_offset()..];
                let at = rest.find("\"nodeClassNames\":").ok_or_else(invalid)? + 17;
                let names = serde_json::Deserializer::from_str(&rest[at..])
                    .into_iter::<Vec<String>>()
                    .next()
                    .ok_or_else(invalid)??;
                let mut classes: HashMap<usize, (u64, u64)> = HashMap::new();
                for node in list.chunks_exact(stride) {
                    let entry = classes.entry(node[2] as usize).or_default();
                    entry.0 += 1;
                    entry.1 += node[1];
                }
                let mut classes: Vec<_> = classes.into_iter().collect();
                classes.sort_unstable_by_key(|(_, (_, size))| std::cmp::Reverse(*size));
                Ok(json!({
                    "path": path,
                    "largestClasses": classes.into_iter().take(25).map(|(name, (count, size))| json!({"class": names.get(name), "count": count, "bytes": size})).collect::<Vec<_>>(),
                }))
            })();
            let _ = reply.send(summary.map(|summary| {
                report["snapshot"] = summary;
                report.into()
            }));
        })?;
  Ok(None)
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::net::Shutdown;

  extern "C" fn connect(_: usize) -> i32 {
    -1
  }
  extern "C" fn inspect(_: usize, _: *const u8, _: usize) -> bool {
    false
  }
  extern "C" fn messages(_: *mut c_void, _: extern "C" fn(*mut c_void, usize, *const u8, usize)) {}
  extern "C" fn contexts(_: *mut c_void, _: extern "C" fn(*mut c_void, usize, u32, u64)) {}
  extern "C" fn wake(_: u64) {}
  extern "C" fn call(
    _: *mut c_void,
    _: *const u8,
    _: usize,
    _: *const u8,
    _: usize,
    _: *mut c_void,
    _: Done,
  ) {
  }
  static NONE: Host = Host {
    connect,
    inspect,
    messages,
    contexts,
    wake,
    call,
  };

  fn ask(port: u16, request: &str) -> (TcpStream, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
      .set_read_timeout(Some(Duration::from_secs(10)))
      .unwrap();
    let request = request.replace("Host: 127.0.0.1", &format!("Host: 127.0.0.1:{port}"));
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = vec![0; 1 << 16];
    let read = stream.read(&mut answer).unwrap();
    (
      stream,
      String::from_utf8_lossy(&answer[..read]).into_owned(),
    )
  }

  #[test]
  fn clients_without_the_token_cannot_take_the_place_of_the_tools_and_numbers_go_on() {
    let file = std::env::temp_dir().join(format!("apps-devtools-test-{}", std::process::id()));
    let port = TcpListener::bind("127.0.0.1:0")
      .unwrap()
      .local_addr()
      .unwrap()
      .port();
    let first = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_millis()
      - 1000;
    let saved = format!("{port} secret {first}");
    std::fs::write(&file, &saved).unwrap();
    unsafe { std::env::set_var("APPS_DEVTOOLS_MCP_FILE", &file) };
    assert!(apps_devtools_mcp_start(0, &NONE).is_null());

    // The numbers of a later start come after the ones of the first start, and nothing writes the file again.
    let logs = br#"[{"method":"Runtime.consoleAPICalled","params":{"type":"log","text":"after","context":"main"}}]"#;
    unsafe { apps_devtools_mcp_logs(logs.as_ptr(), logs.len()) };
    assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    let body = r#"{"since":1000000}"#;
    let (_, answer) = ask(
      port,
      &format!(
        "POST /secret/console HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
      ),
    );
    let line = answer.lines().last().unwrap();
    let number: u64 = line.split(' ').next().unwrap().parse().unwrap();
    assert!(
      (1_000_001..2_000_000).contains(&number) && line.ends_with("[log] main: after"),
      "{answer}"
    );
    // A head over 64 KB ends the connection before its deadline.
    let mut big = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let started = Instant::now();
    let _ = big.write_all(&[b'a'; 128 << 10]);
    big.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    assert!(!matches!(big.read(&mut [0; 16]), Ok(read) if read > 0));
    assert!(started.elapsed() < Duration::from_secs(2));

    // A request without the token gets 403 and the connection closes, even with keep-alive.
    for _ in 0..20 {
      let (mut stream, answer) = ask(port, "GET /wrong/ HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
      assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
      assert_eq!(stream.read(&mut [0; 16]).unwrap(), 0);
    }
    // 64 silent connections can't keep the tools out: the oldest one gets 503 and closes.
    let mut strangers: Vec<_> = (0..64)
      .map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap())
      .collect();
    std::thread::sleep(Duration::from_millis(200));
    let mut tools = Vec::new();
    for _ in 0..16 {
      let (stream, answer) = ask(port, "GET /secret/ HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
      assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
      tools.push(stream);
    }
    let mut pushed = String::new();
    strangers[0].read_to_string(&mut pushed).unwrap();
    assert!(pushed.starts_with("HTTP/1.1 503"), "{pushed}");
    let (_, answer) = ask(port, "GET /secret/ HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    // A head that comes one byte at a time must still end 3 seconds after the accept.
    let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let started = Instant::now();
    while slow.write_all(b"G").is_ok() && started.elapsed() < Duration::from_secs(8) {
      std::thread::sleep(Duration::from_millis(500));
      slow
        .set_read_timeout(Some(Duration::from_millis(1)))
        .unwrap();
      if matches!(slow.read(&mut [0; 16]), Ok(0)) {
        break;
      }
    }
    assert!(
      started.elapsed() < Duration::from_secs(5),
      "{:?}",
      started.elapsed()
    );
    for stream in tools {
      stream.shutdown(Shutdown::Both).unwrap();
    }
    let _ = std::fs::remove_file(file);
  }
}
