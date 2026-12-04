pub(crate) mod crypto;
pub mod dom;
pub(crate) mod platform;
pub(crate) mod serve;
pub(crate) mod storage;
pub(crate) mod tcp;
pub(crate) mod terminal;
pub(crate) mod websocket;
pub(crate) mod worker;

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http_body_util::BodyExt;
use hyper_util::client::legacy::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
  collections::HashMap,
  io::Write,
  sync::{Arc, OnceLock},
  time::Duration,
};
use tokio::sync::mpsc::{self, Receiver, Sender, error::TryRecvError};
use url::{Url, quirks};

static NETWORK: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static TLS: [OnceLock<Arc<rustls::ClientConfig>>; 2] = [OnceLock::new(), OnceLock::new()];
static ROOTS: [OnceLock<Arc<NativeRoots>>; 2] = [OnceLock::new(), OnceLock::new()];
type Verifier = Option<Arc<rustls::client::WebPkiServerVerifier>>;
// The OS roots, and the OS roots with NODE_EXTRA_CA_CERTS for Node APIs.
static LOADED: OnceLock<[Verifier; 2]> = OnceLock::new();

// Boxed, so all network tasks share one compiled task.
pub(crate) fn boxed(
  future: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
  Box::pin(future)
}

pub(crate) fn network() -> Result<&'static tokio::runtime::Runtime> {
  if NETWORK.get().is_none() {
    let mut builder = tokio::runtime::Builder::new_current_thread();
    #[cfg(target_os = "macos")]
    builder.on_thread_park(crate::malloc::flush);
    let runtime = builder.enable_all().build()?;
    // A current-thread runtime runs its tasks and IO only while a thread waits in its `block_on`.
    if NETWORK.set(runtime).is_ok() {
      std::thread::Builder::new()
        .name("apps-network".into())
        .spawn(|| {
          NETWORK
            .get()
            .unwrap()
            .block_on(std::future::pending::<()>())
        })?;
    }
  }
  Ok(NETWORK.get().unwrap())
}

#[derive(Debug)]
pub(crate) struct NativeRoots(bool, rustls::crypto::WebPkiSupportedAlgorithms);

impl rustls::client::danger::ServerCertVerifier for NativeRoots {
  fn verify_server_cert(
    &self,
    end_entity: &rustls::pki_types::CertificateDer<'_>,
    intermediates: &[rustls::pki_types::CertificateDer<'_>],
    server_name: &rustls::pki_types::ServerName<'_>,
    ocsp_response: &[u8],
    now: rustls::pki_types::UnixTime,
  ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
    self
      .verifier()
      .ok_or_else(|| rustls::Error::General("No root certificates".into()))?
      .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
  }

  fn verify_tls12_signature(
    &self,
    message: &[u8],
    cert: &rustls::pki_types::CertificateDer<'_>,
    dss: &rustls::DigitallySignedStruct,
  ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls12_signature(message, cert, dss, &self.1)
  }

  fn verify_tls13_signature(
    &self,
    message: &[u8],
    cert: &rustls::pki_types::CertificateDer<'_>,
    dss: &rustls::DigitallySignedStruct,
  ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls13_signature(message, cert, dss, &self.1)
  }

  fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
    self.1.supported_schemes()
  }
}

impl NativeRoots {
  fn verifier(&self) -> Option<&Arc<rustls::client::WebPkiServerVerifier>> {
    LOADED.get_or_init(|| {
      use rustls::pki_types::{CertificateDer, pem::PemObject};
      let mut roots = rustls::RootCertStore::empty();
      roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
      let build = |roots| {
        rustls::client::WebPkiServerVerifier::builder(Arc::new(roots))
          .build()
          .ok()
      };
      let plain = build(roots.clone());
      let Some(path) = std::env::var_os("NODE_EXTRA_CA_CERTS") else {
        return [plain.clone(), plain];
      };
      match std::fs::read(&path) {
        Ok(pem) => {
          roots.add_parsable_certificates(CertificateDer::pem_slice_iter(&pem).flatten());
          [plain, build(roots)]
        }
        Err(error) => {
          eprintln!(
            "Warning: Ignoring extra certs from `{}`, load failed: {error}",
            path.display()
          );
          [plain.clone(), plain]
        }
      }
    })[usize::from(self.0)]
    .as_ref()
  }
}

// Loading the OS root certificates takes about 100 ms, so it runs on a thread of its own, not on the network thread.
// One thread loads them, and all connections that start meanwhile wait for it.
pub(crate) async fn load_roots() {
  static LOADING: OnceLock<tokio::sync::watch::Receiver<bool>> = OnceLock::new();
  if LOADED.get().is_none() {
    let mut loaded = LOADING
      .get_or_init(|| {
        let (done, loaded) = tokio::sync::watch::channel(false);
        let _ = std::thread::Builder::new().spawn(move || {
          roots(false).verifier();
          done.send_replace(true);
        });
        loaded
      })
      .clone();
    let _ = loaded.wait_for(|loaded| *loaded).await;
  }
}

/// `node` adds the certificates of NODE_EXTRA_CA_CERTS, as Node.js does for its APIs.
pub(crate) fn roots(node: bool) -> Arc<NativeRoots> {
  ROOTS[usize::from(node)]
    .get_or_init(|| {
      Arc::new(NativeRoots(
        node,
        rustls::crypto::ring::default_provider().signature_verification_algorithms,
      ))
    })
    .clone()
}

pub(crate) fn tls(node: bool) -> Arc<rustls::ClientConfig> {
  TLS[usize::from(node)]
    .get_or_init(|| {
      Arc::new(
        rustls::ClientConfig::builder()
          .dangerous()
          .with_custom_certificate_verifier(roots(node))
          .with_no_client_auth(),
      )
    })
    .clone()
}

pub fn download(url: &str) -> Result<Vec<u8>> {
  let client: Client<_, http_body_util::Empty<bytes::Bytes>> =
    Client::builder(hyper_util::rt::TokioExecutor::new()).build(hyper_rustls::HttpsConnector::new(
      Connector(false),
      tls(false),
      false,
      Arc::new(hyper_rustls::DefaultServerNameResolver::default()),
    ));
  network()?.block_on(async {
    let mut url = Url::parse(url)?;
    for _ in 0..20 {
      ensure!(
        matches!(url.scheme(), "http" | "https"),
        "Cannot download {url}"
      );
      let response = client.get(url.as_str().parse()?).await?;
      let status = response.status();
      if status.is_redirection()
        && let Some(location) = response.headers().get("location")
      {
        url = url.join(location.to_str()?)?;
        continue;
      }
      ensure!(status.is_success(), "Cannot download {url}: HTTP {status}");
      return Ok(response.into_body().collect().await?.to_bytes().to_vec());
    }
    bail!("Too many redirects: {url}")
  })
}

// Moves up to 64 events of one source. `None` while it stays open, `Some(false)` when it ended without a last event.
pub(crate) fn drain(
  events: &mut Vec<Value>,
  id: u64,
  receiver: &mut Receiver<crate::jsc::payload::Payload>,
  last: &[&str],
) -> Option<bool> {
  for _ in 0..64 {
    match receiver.try_recv() {
      Ok(event) => {
        let mut event = event.into_value();
        let done = last.iter().any(|kind| event["kind"] == *kind);
        event["id"] = json!(id);
        events.push(event);
        if done {
          return Some(true);
        }
      }
      Err(TryRecvError::Empty) => return None,
      Err(TryRecvError::Disconnected) => return Some(false),
    }
  }
  None
}

pub(crate) fn bytes(value: &Value) -> Result<Vec<u8>> {
  if let Some(bytes) = crate::jsc::payload::read(value) {
    return bytes.map(Vec::from);
  }
  Ok(match value.as_str() {
    Some(text) => STANDARD.decode(text)?,
    None => Vec::deserialize(value)?,
  })
}

static LISTENING: std::sync::Mutex<Vec<std::net::SocketAddr>> = std::sync::Mutex::new(Vec::new());

pub(crate) struct Listening(std::net::SocketAddr);

impl Listening {
  pub(crate) fn new(address: std::net::SocketAddr) -> Self {
    LISTENING
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner)
      .push(address);
    Self(address)
  }
}

impl Drop for Listening {
  fn drop(&mut self) {
    let mut addresses = LISTENING
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(index) = addresses.iter().position(|&address| address == self.0) {
      addresses.swap_remove(index);
    }
  }
}

pub(crate) static LOCAL_NETWORK: std::sync::atomic::AtomicBool =
  std::sync::atomic::AtomicBool::new(false);

// The error of an address that the private-network rule blocks.
#[derive(Debug)]
pub(crate) struct PrivateNetwork;
impl std::fmt::Display for PrivateNetwork {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("Pages cannot access private networks")
  }
}
impl std::error::Error for PrivateNetwork {}
impl PrivateNetwork {
  // Only this rule ends an `EventSource`. Other permission errors, like a sandbox or a firewall, let it connect again.
  fn caused(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
      cause
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::get_ref)
        .is_some_and(|inner| inner.is::<PrivateNetwork>())
    })
  }
}

// Check every resolved address, including redirects. Permit private networks only on loopback ports bound by
// this app.
pub(crate) async fn connect(
  host: &str,
  port: u16,
  restricted: bool,
) -> std::io::Result<tokio::net::TcpStream> {
  let mut addresses: Vec<_> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port))
    .await
    .map_err(|error| std::io::Error::new(std::io::ErrorKind::NotFound, error))?
    .collect();
  if restricted && !LOCAL_NETWORK.load(std::sync::atomic::Ordering::Relaxed) {
    let listening = LISTENING
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    addresses.retain(|address| {
      !private_address(address.ip())
        || address.ip().is_loopback()
          && listening.iter().any(|bound| {
            bound.port() == address.port()
              && (bound.ip() == address.ip()
                || bound.ip().is_unspecified() && bound.is_ipv4() == address.is_ipv4())
          })
    });
    if addresses.is_empty() {
      return Err(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        PrivateNetwork,
      ));
    }
  }
  use futures_util::future::{Either, select};
  let ipv6 = addresses
    .first()
    .ok_or(std::io::ErrorKind::NotFound)?
    .is_ipv6();
  let (preferred, other): (Vec<_>, Vec<_>) = addresses
    .into_iter()
    .partition(|address| address.is_ipv6() == ipv6);
  let mut first = std::pin::pin!(tokio::net::TcpStream::connect(preferred.as_slice()));
  let stream = match tokio::time::timeout(Duration::from_millis(300), &mut first).await {
    Ok(Ok(stream)) => stream,
    Ok(Err(error)) if other.is_empty() => return Err(error),
    Ok(Err(_)) => tokio::net::TcpStream::connect(other.as_slice()).await?,
    Err(_) if other.is_empty() => first.await?,
    Err(_) => {
      let second = std::pin::pin!(tokio::net::TcpStream::connect(other.as_slice()));
      match select(first, second).await {
        Either::Left((Ok(stream), _)) | Either::Right((Ok(stream), _)) => stream,
        Either::Left((Err(_), rest)) | Either::Right((Err(_), rest)) => rest.await?,
      }
    }
  };
  let _ = stream.set_nodelay(true);
  Ok(stream)
}

fn private_address(ip: std::net::IpAddr) -> bool {
  match ip {
    std::net::IpAddr::V4(ip) => {
      let [a, b, _, _] = ip.octets();
      ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || a == 0
        || a >= 240
        || (a == 100 && (64..=127).contains(&b))
    }
    std::net::IpAddr::V6(ip) => {
      let s = ip.segments();
      // NAT64 prefixes reach the embedded IPv4 address, so check that address instead.
      if s[0] == 0x64 && s[1] == 0xff9b && (s[2..6] == [0; 4] || s[2] == 1) {
        let [a, b, c, d] = [(s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8];
        return private_address(std::net::Ipv4Addr::new(a, b, c, d).into());
      }
      ip.to_ipv4_mapped().map_or_else(
        || {
          ip.is_loopback()
            || ip.is_unspecified()
            || ip.is_multicast()
            || s[..6] == [0; 6]
            || (s[0] & 0xfe00) == 0xfc00
            || (s[0] & 0xffc0) == 0xfe80
            || (s[0] & 0xffc0) == 0xfec0
        },
        |ip| private_address(ip.into()),
      )
    }
  }
}

type Agent = Client<
  hyper_rustls::HttpsConnector<Connector>,
  http_body_util::combinators::UnsyncBoxBody<bytes::Bytes, std::io::Error>,
>;

#[derive(Clone)]
struct Connector(bool);

impl tower_service::Service<hyper::Uri> for Connector {
  type Response = hyper_util::rt::TokioIo<tokio::net::TcpStream>;
  type Error = std::io::Error;
  type Future = std::pin::Pin<Box<dyn Future<Output = std::io::Result<Self::Response>> + Send>>;

  fn poll_ready(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
    std::task::Poll::Ready(Ok(()))
  }

  fn call(&mut self, uri: hyper::Uri) -> Self::Future {
    let restricted = self.0;
    Box::pin(async move {
      let host = uri.host().ok_or(std::io::ErrorKind::InvalidInput)?;
      let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("https") {
          443
        } else {
          80
        });
      let connecting =
        tokio::time::timeout(Duration::from_secs(30), connect(host, port, restricted));
      let (stream, ()) = if uri.scheme_str() == Some("https") {
        tokio::join!(connecting, load_roots())
      } else {
        (connecting.await, ())
      };
      let stream = stream.map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))??;
      Ok(hyper_util::rt::TokioIo::new(stream))
    })
  }
}

struct Fetch {
  events: Receiver<crate::jsc::payload::Payload>,
  demand: Sender<()>,
  upload: Sender<Option<bytes::Bytes>>,
  task: tokio::task::JoinHandle<()>,
}

impl Drop for Fetch {
  fn drop(&mut self) {
    self.task.abort();
  }
}

pub struct State {
  role: crate::jsc::Role,
  // Set by other contexts when they queue a storage event or a channel message for this one.
  pub(crate) events: Arc<std::sync::atomic::AtomicBool>,
  platform: crate::web::platform::State,
  servers: crate::web::serve::State,
  sockets: crate::web::websocket::State,
  workers: crate::web::worker::State,
  tcp: crate::web::tcp::State,
  storage: crate::web::storage::State,
  next_id: u64,
  fetches: HashMap<u64, Fetch>,
  agent: Option<Agent>,
  assets: std::sync::Arc<HashMap<String, std::path::PathBuf>>,
  // Files of the app that the blocking pool has read for `fetch()`.
  reads: (
    std::sync::mpsc::Sender<crate::jsc::payload::Payload>,
    std::sync::mpsc::Receiver<crate::jsc::payload::Payload>,
  ),
  canceled: HashMap<u64, std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

pub(crate) fn url(input: &str, base: Option<&str>, set: Option<(&str, &str)>) -> Result<Url> {
  let base = base.map(Url::parse).transpose()?;
  let mut url = Url::options().base_url(base.as_ref()).parse(input)?;
  if let Some((key, value)) = set {
    match key {
      "href" => quirks::set_href(&mut url, value)?,
      "protocol" => {
        let _ = quirks::set_protocol(&mut url, value);
      }
      "username" => {
        let _ = quirks::set_username(&mut url, value);
      }
      "password" => {
        let _ = quirks::set_password(&mut url, value);
      }
      "host" => {
        let _ = quirks::set_host(&mut url, value);
      }
      "hostname" => {
        let _ = quirks::set_hostname(&mut url, value);
      }
      "port" => {
        let _ = quirks::set_port(&mut url, value);
      }
      "pathname" => quirks::set_pathname(&mut url, value),
      "search" => quirks::set_search(&mut url, value),
      "hash" => quirks::set_hash(&mut url, value),
      _ => bail!("Invalid URL component"),
    }
  }
  Ok(url)
}

impl State {
  pub(crate) fn new(
    role: crate::jsc::Role,
    assets: std::sync::Arc<HashMap<String, std::path::PathBuf>>,
    run_worker: crate::web::worker::Run,
  ) -> Self {
    let events = Arc::<std::sync::atomic::AtomicBool>::default();
    Self {
      role,
      platform: Default::default(),
      servers: Default::default(),
      sockets: Default::default(),
      workers: crate::web::worker::State::new(run_worker, !role.has_node_apis(), events.clone()),
      tcp: Default::default(),
      storage: crate::web::storage::State::new(events.clone()),
      events,
      next_id: 0,
      fetches: HashMap::new(),
      agent: None,
      assets,
      reads: std::sync::mpsc::channel(),
      canceled: HashMap::new(),
    }
  }

  pub fn configure_storage(&mut self, app: &crate::bundle::AppInfo, window: Option<u64>) {
    let namespace = app.name.as_deref().unwrap_or("apps");
    self.storage.configure(namespace, window);
    self.workers.configure(app);
  }
  pub fn call(&mut self, op: &str, args: &mut Value) -> Result<Value> {
    match op {
      "params.parse" => Ok(json!(
        url::form_urlencoded::parse(args[0].as_str().context("Expected query")?.as_bytes())
          .collect::<Vec<_>>()
      )),
      // A read of a small file costs less than a hop to the pool, so it returns the bytes at once.
      "asset" => {
        let url = Url::parse(args[0].as_str().context("Expected URL")?)?;
        let Some(path) = self.assets.get(url.path().trim_start_matches('/')).cloned() else {
          return Ok(Value::Null);
        };
        if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= 256 << 10) {
          return Ok(std::fs::read(&path).map_or(Value::Null, crate::jsc::payload::write));
        }
        self.next_id += 1;
        let (id, sender, wake) = (
          self.next_id,
          self.reads.0.clone(),
          crate::jsc::Waker::current(),
        );
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.canceled.insert(id, cancel.clone());
        crate::node::blocking(move || {
          let canceled = || cancel.load(std::sync::atomic::Ordering::Relaxed);
          let data = (!canceled()).then(|| std::fs::read(path).ok()).flatten();
          let event = match data.filter(|_| !canceled()) {
            Some(data) => {
              crate::jsc::payload::Payload::with_bytes(json!({"id": id}), "bytes", data)
            }
            None => json!({"id": id}).into(),
          };
          if sender.send(event).is_ok() {
            wake.wake();
          }
        })?;
        Ok(json!(id))
      }
      "asset.cancel" => {
        if let Some(cancel) = self
          .canceled
          .remove(&args[0].as_u64().context("Expected read ID")?)
        {
          cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(Value::Null)
      }
      "asset.poll" => Ok(json!(
        self
          .reads
          .1
          .try_iter()
          .map(|event| {
            let value = event.into_value();
            self
              .canceled
              .remove(&value["id"].as_u64().unwrap_or_default());
            value
          })
          .collect::<Vec<_>>()
      )),
      "fetch.start" => {
        ensure!(self.fetches.len() < 256, "Too many active fetch requests");
        let mut url = Url::parse(args[0]["url"].as_str().context("Expected URL")?)?;
        ensure!(
          matches!(url.scheme(), "http" | "https"),
          "Fetch supports HTTP and HTTPS URLs"
        );
        ensure!(
          url.username().is_empty() && url.password().is_none(),
          "URL credentials are not supported"
        );
        url.set_fragment(None);
        let mut method = args[0]["method"]
          .as_str()
          .context("Expected method")?
          .to_owned();
        let mut headers: Vec<(String, String)> =
          serde_json::from_value(args[0]["headers"].clone())?;
        headers.retain(|(name, _)| {
          let name = name.to_ascii_lowercase();
          !matches!(
            name.as_str(),
            "host"
              | "content-length"
              | "transfer-encoding"
              | "connection"
              | "upgrade"
              | "keep-alive"
              | "te"
              | "trailer"
              | "expect"
          ) && !name.starts_with("proxy-")
        });
        let mut body = bytes::Bytes::from(bytes(&args[0]["body"])?);
        let redirect = args[0]["redirect"].as_str().unwrap_or("follow").to_owned();
        let network = network()?;
        let renderer = !self.role.has_node_apis();
        let agent = self
          .agent
          .get_or_insert_with(|| {
            Client::builder(hyper_util::rt::TokioExecutor::new())
              .pool_timer(hyper_util::rt::TokioTimer::new())
              .build(hyper_rustls::HttpsConnector::new(
                Connector(renderer),
                tls(self.role.trusts_extra_web_roots()),
                false,
                Arc::new(hyper_rustls::DefaultServerNameResolver::default()),
              ))
          })
          .clone();
        let (events_tx, events) = mpsc::channel(64);
        let (demand, mut demand_rx) = mpsc::channel(1);
        let (upload, upload_rx) = mpsc::channel::<Option<bytes::Bytes>>(16);
        let mut upload_rx = (args[0]["stream"] == true).then_some(upload_rx);
        let wake = crate::jsc::Waker::current();
        let task = network.spawn(boxed(async move {
                    let result: Result<()> = async {
                        if upload_rx.is_some() { for _ in 0..16 { if events_tx.send(json!({"kind":"upload"}).into()).await.is_err() { return Ok(()); } } wake.wake(); }
                        let mut redirects = 0;
                        let response = loop {
                            let mut request = hyper::Request::builder().method(method.as_bytes()).uri(url.as_str());
                            for (name, value) in &headers { request = request.header(name, value); }
                            let has = |name: &str| headers.iter().any(|(key, _)| key.eq_ignore_ascii_case(name));
                            if !has("accept") { request = request.header("accept", "*/*"); }
                            if !has("accept-encoding") && !has("range") { request = request.header("accept-encoding", "gzip"); }
                            let streaming = upload_rx.is_some();
                            let request_body = if let Some(receiver) = upload_rx.take() {
                                let sender = (events_tx.clone(), wake.clone());
                                http_body_util::StreamBody::new(futures_util::stream::unfold((receiver, sender), |(mut receiver, sender)| async move {
                                    let chunk = receiver.recv().await.flatten()?;
                                    sender.0.send(json!({"kind": "upload"}).into()).await.ok()?;
                                    sender.1.wake();
                                    Some((Ok::<_, std::io::Error>(hyper::body::Frame::data(chunk)), (receiver, sender)))
                                })).boxed_unsync()
                            } else { http_body_util::Full::new(body.clone()).map_err(|never| match never {}).boxed_unsync() };
                            let response = agent.request(request.body(request_body)?).await?;
                            let status = response.status().as_u16();
                            if !matches!(status, 301 | 302 | 303 | 307 | 308) { break response; }
                            ensure!(redirect != "error", "Redirect is not allowed");
                            if redirect == "manual" { break response; }
                            let Some(location) = response.headers().get("location") else { break response; };
                            ensure!(redirects < 20, "Too many redirects");
                            let mut next = url.join(location.to_str()?)?;
                            ensure!(matches!(next.scheme(), "http" | "https"), "Invalid redirect scheme");
                            ensure!(next.username().is_empty() && next.password().is_none(), "Redirect credentials are not supported");
                            next.set_fragment(None);
                            if url.origin() != next.origin() {
                                headers.retain(|(name, _)| !matches!(name.as_str(), "authorization" | "proxy-authorization" | "cookie"));
                            }
                            ensure!(!streaming || status == 303, "Cannot replay a stream body after a redirect");
                            if (matches!(status, 301 | 302) && method == "POST") || (status == 303 && method != "GET" && method != "HEAD") {
                                method = "GET".into();
                                body = bytes::Bytes::new();
                                headers.retain(|(name, _)| !matches!(name.as_str(), "content-type" | "content-length" | "content-encoding" | "content-language" | "content-location"));
                            }
                            url = next;
                            redirects += 1;
                        };
                        let (parts, mut response) = response.into_parts();
                        let mut gzip = parts.headers.get_all("content-encoding").iter().any(|value| value == "gzip").then(|| flate2::write::GzDecoder::new(Vec::new()));
                        let headers: Vec<_> = parts.headers.iter().filter(|(name, _)| gzip.is_none() || !matches!(name.as_str(), "content-encoding" | "content-length")).map(|(name, value)| {
                            (name.as_str(), value.as_bytes().iter().map(|&b| char::from(b)).collect::<String>())
                        }).collect();
                        let metadata = json!({"kind": "headers", "status": parts.status.as_u16(),
                            "statusText": parts.status.canonical_reason().unwrap_or(""), "headers": headers,
                            "url": url.as_str(), "redirected": redirects > 0});
                        if events_tx.send(metadata.into()).await.is_err() { return Ok(()); }
                        wake.wake();
                        let (mut buffer, mut input, mut wanted, mut ended, mut pulled) = (Vec::new(), bytes::Bytes::new(), false, false, false);
                        loop {
                            // Limit read-ahead before the first pull: unread bodies retain buffers until GC.
                            let limit = if pulled { 1 << 20 } else { 64 << 10 };
                            // Gzip data can inflate 1000 times, so inflate it in small steps.
                            while !input.is_empty() && buffer.len() < limit {
                                match &mut gzip {
                                    Some(decoder) => { decoder.write_all(&input.split_to(input.len().min(4096)))?; buffer.append(decoder.get_mut()); }
                                    None => buffer.extend_from_slice(&std::mem::take(&mut input)),
                                }
                            }
                            if wanted && (ended || !buffer.is_empty()) {
                                wanted = false;
                                let done = buffer.is_empty();
                                let event = if done { json!({"kind": "done"}).into() } else { crate::jsc::payload::Payload::with_bytes(json!({"kind":"chunk"}), "bytes", std::mem::take(&mut buffer)) };
                                if events_tx.send(event).await.is_err() { break; }
                                wake.wake();
                                if done { break; }
                                continue;
                            }
                            tokio::select! {
                                demand = demand_rx.recv() => { if demand.is_none() { break; } wanted = true; pulled = true; }
                                frame = response.frame(), if !ended && input.is_empty() && buffer.len() < limit => match frame.transpose()? {
                                    Some(frame) => input = frame.into_data().unwrap_or_default(),
                                    None => {
                                        if let Some(decoder) = gzip.as_mut().filter(|decoder| decoder.header().is_some()) { decoder.try_finish()?; buffer.append(decoder.get_mut()); }
                                        ended = true;
                                    }
                                },
                            }
                        }
                        Ok(())
                    }.await;
                    if let Err(error) = result {
                        let mut event = json!({"kind": "error", "message": format!("{error:#}"), "blocked": PrivateNetwork::caused(&error)});
                        // Node contexts get the system error, as the `cause` of Node's fetch has it.
                        if let Some(io) = error.chain().find_map(|error| error.downcast_ref::<std::io::Error>()).filter(|_| !renderer) {
                            let lookup = io.kind() == std::io::ErrorKind::NotFound && io.raw_os_error().is_none();
                            event["code"] = (if lookup { "ENOTFOUND" } else { crate::node::code(io) }).into();
                            event["errno"] = (if lookup { Some(-3008) } else { crate::node::errno(io) }).into();
                            event["syscall"] = (if lookup { "getaddrinfo" } else { "connect" }).into();
                        }
                        let _ = events_tx.send(event.into()).await;
                        wake.wake();
                    }
                }));
        self.next_id += 1;
        self.fetches.insert(
          self.next_id,
          Fetch {
            events,
            demand,
            upload,
            task,
          },
        );
        Ok(json!(self.next_id))
      }
      "fetch.upload" => {
        if let Some(fetch) = self
          .fetches
          .get(&args[0].as_u64().context("Expected fetch ID")?)
        {
          let chunk = if args[1].is_null() {
            None
          } else {
            Some(bytes::Bytes::from(bytes(&args[1])?))
          };
          if let Err(mpsc::error::TrySendError::Full(_)) = fetch.upload.try_send(chunk) {
            bail!("Upload is not ready");
          }
        }
        Ok(Value::Null)
      }
      "fetch.pull" => {
        if let Some(fetch) = self
          .fetches
          .get(&args[0].as_u64().context("Expected fetch ID")?)
        {
          let _ = fetch.demand.try_send(());
        }
        Ok(Value::Null)
      }
      "fetch.cancel" => {
        self
          .fetches
          .remove(&args[0].as_u64().context("Expected fetch ID")?);
        Ok(Value::Null)
      }
      "fetch.poll" => {
        let mut events = Vec::new();
        self.fetches.retain(|&id, fetch| {
          match drain(&mut events, id, &mut fetch.events, &["done", "error"]) {
            None => true,
            Some(clean) => {
              if !clean {
                events.push(json!({"id": id, "kind": "error", "message": "Fetch worker closed"}));
              }
              false
            }
          }
        });
        Ok(json!(events))
      }
      "cpus" => Ok(
        std::thread::available_parallelism()
          .map_or(1, |count| count.get())
          .into(),
      ),
      _ => match op.split_once('.') {
        Some(("platform", op)) => self.platform.call(op, args),
        Some(("serve", op)) => self
          .servers
          .call(op, args, &mut self.sockets, &mut self.tcp),
        Some(("socket", op)) => self.sockets.call(op, args, self.role),
        Some(("crypto", op)) => crate::web::crypto::call(op, args),
        Some(("worker", op)) => self.workers.call(op, args),
        Some(("tcp", op)) => self.tcp.call(op, args),
        Some(("storage", op)) => self.storage.call(op, args),
        _ => bail!("Unknown web operation: {op}"),
      },
    }
  }
}

pub(crate) unsafe extern "C" fn url_parts(
  ctx: crate::jsc::Ptr,
  _: crate::jsc::Ptr,
  _: crate::jsc::Ptr,
  count: usize,
  args: *const crate::jsc::Ptr,
  exception: *mut crate::jsc::Ptr,
) -> crate::jsc::Ptr {
  crate::jsc::encoding::native(ctx, count, args, exception, |api, arg| {
    use ::url::Position::*;
    let text = |index| {
      api
        .chars(ctx, arg(index))
        .map(|chars| api.utf8_string(chars))
    };
    let (input, base) = (text(0).context("Expected URL")?, text(1));
    let (key, value) = (text(2), text(3));
    let url = url(
      &input,
      base.as_deref(),
      key.as_deref().zip(value.as_deref()),
    )?;
    let href = url.as_str();
    let ascii = href.is_ascii();
    let mut items = [std::ptr::null_mut(); 11];
    items[0] = api.utf8(ctx, href.as_bytes())?;
    for (item, position) in items[1..].iter_mut().zip([
      AfterScheme,
      BeforeUsername,
      AfterUsername,
      BeforePassword,
      AfterPassword,
      BeforeHost,
      AfterHost,
      AfterPort,
      AfterPath,
      AfterQuery,
    ]) {
      // Without a password, the url crate puts the end of the password after the `@`.
      let position = match position {
        BeforePassword | AfterPassword if url.password().is_none() => AfterUsername,
        position => position,
      };
      let end = url[..position].len();
      let end = if ascii {
        end
      } else {
        href[..end].encode_utf16().count()
      };
      *item = api.make_number(ctx, end as f64);
    }
    Ok(api.array(ctx, &items))
  })
}

#[cfg(test)]
mod tests {
  #[test]
  fn only_the_private_network_rule_blocks() {
    let blocked = |inner: std::io::Error| {
      super::PrivateNetwork::caused(&anyhow::Error::new(inner).context("Fetch failed"))
    };
    let denied = std::io::ErrorKind::PermissionDenied;
    assert!(blocked(std::io::Error::new(denied, super::PrivateNetwork)));
    assert!(!blocked(std::io::Error::new(
      denied,
      "Operation not permitted"
    )));
    assert!(!blocked(std::io::Error::from(denied)));
  }
}
