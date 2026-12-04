pub(crate) mod child_process;
pub(crate) mod ffi;
mod fs;
pub(crate) mod napi;
pub(crate) mod pty;
pub(crate) mod sqlite;
pub(crate) mod system;

use anyhow::{Context, Result};
use fs::Files;
use notify::{RecursiveMode, Watcher};
use serde_json::{Value, json};
use std::{
  collections::HashMap,
  path::Path,
  sync::{Arc, Mutex, mpsc},
};
use system::{Codec, Hasher};

pub(crate) fn bytes(value: &Value) -> Result<&[u8]> {
  if let Some(bytes) = crate::jsc::payload::slice(value) {
    return bytes;
  }
  Ok(value.as_str().context("Expected bytes")?.as_bytes())
}

#[cfg(unix)]
pub(crate) type Exit = u32;
#[cfg(windows)]
pub(crate) type Exit = std::os::windows::io::OwnedHandle;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
  fn WaitForSingleObject(handle: std::os::windows::io::RawHandle, milliseconds: u32) -> u32;
}

// Calls `done` once the child exits, and leaves it to its owner to reap. On macOS and Linux the network thread waits
// for a kqueue or a pidfd of the child, so children need no threads of their own.
pub(crate) fn on_exit(child: Exit, done: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
  #[cfg(any(target_os = "macos", target_os = "linux"))]
  {
    use std::os::fd::{FromRawFd, OwnedFd};
    #[cfg(target_os = "macos")]
    let fd = unsafe {
      use std::os::fd::AsRawFd;
      let queue = libc::kqueue();
      if queue < 0 {
        return Err(std::io::Error::last_os_error());
      }
      let queue = OwnedFd::from_raw_fd(queue);
      let mut change: libc::kevent = std::mem::zeroed();
      change.ident = child as usize;
      change.filter = libc::EVFILT_PROC;
      change.flags = libc::EV_ADD | libc::EV_ONESHOT;
      change.fflags = libc::NOTE_EXIT;
      if libc::kevent(
        queue.as_raw_fd(),
        &change,
        1,
        std::ptr::null_mut(),
        0,
        std::ptr::null(),
      ) < 0
      {
        let error = std::io::Error::last_os_error();
        // The child has already exited.
        if error.raw_os_error() == Some(libc::ESRCH) {
          done();
          return Ok(());
        }
        return Err(error);
      }
      Some(queue)
    };
    // Kernels before 5.3 have no pidfd, and use a thread below.
    #[cfg(target_os = "linux")]
    let fd = match unsafe { libc::syscall(libc::SYS_pidfd_open, child as libc::pid_t, 0) } {
      fd if fd >= 0 => Some(unsafe { OwnedFd::from_raw_fd(fd as i32) }),
      _ => None,
    };
    if let Some(fd) = fd {
      let runtime = crate::web::network().map_err(std::io::Error::other)?;
      let _guard = runtime.enter();
      // SAFETY: the `AsyncFd` owns the descriptor, so it stays open while it is registered.
      let fd = unsafe {
        tokio::io::unix::AsyncFd::register_with_interest(fd, tokio::io::Interest::READABLE)
      }?;
      runtime.spawn(crate::web::boxed(async move {
        let _ = fd.readable().await;
        done();
      }));
      return Ok(());
    }
  }
  std::thread::Builder::new()
    .name("apps-exit".into())
    .spawn(move || {
      // WNOWAIT keeps the zombie, so the PID cannot be reused while this waits.
      #[cfg(unix)]
      while unsafe {
        let mut info = std::mem::zeroed();
        libc::waitid(
          libc::P_PID,
          child as libc::id_t,
          &mut info,
          libc::WEXITED | libc::WNOWAIT,
        )
      } != 0
        && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
      {}
      #[cfg(windows)]
      unsafe {
        WaitForSingleObject(
          std::os::windows::io::AsRawHandle::as_raw_handle(&child),
          u32::MAX,
        );
      }
      done();
    })?;
  Ok(())
}

#[cfg(unix)]
const ERRNO: &[(&str, i32)] = &[
  ("E2BIG", libc::E2BIG),
  ("EACCES", libc::EACCES),
  ("EADDRINUSE", libc::EADDRINUSE),
  ("EADDRNOTAVAIL", libc::EADDRNOTAVAIL),
  ("EAGAIN", libc::EAGAIN),
  ("EBADF", libc::EBADF),
  ("EBUSY", libc::EBUSY),
  ("ECHILD", libc::ECHILD),
  ("ECONNABORTED", libc::ECONNABORTED),
  ("ECONNREFUSED", libc::ECONNREFUSED),
  ("ECONNRESET", libc::ECONNRESET),
  ("EEXIST", libc::EEXIST),
  ("EFBIG", libc::EFBIG),
  ("EHOSTUNREACH", libc::EHOSTUNREACH),
  ("EINTR", libc::EINTR),
  ("EINVAL", libc::EINVAL),
  ("EIO", libc::EIO),
  ("EISDIR", libc::EISDIR),
  ("ELOOP", libc::ELOOP),
  ("EMFILE", libc::EMFILE),
  ("EMLINK", libc::EMLINK),
  ("ENAMETOOLONG", libc::ENAMETOOLONG),
  ("ENETUNREACH", libc::ENETUNREACH),
  ("ENFILE", libc::ENFILE),
  ("ENOENT", libc::ENOENT),
  ("ENOMEM", libc::ENOMEM),
  ("ENOSPC", libc::ENOSPC),
  ("ENOSYS", libc::ENOSYS),
  ("ENOTCONN", libc::ENOTCONN),
  ("ENOTDIR", libc::ENOTDIR),
  ("ENOTEMPTY", libc::ENOTEMPTY),
  ("ENOTSUP", libc::ENOTSUP),
  ("EPERM", libc::EPERM),
  ("EPIPE", libc::EPIPE),
  ("EROFS", libc::EROFS),
  ("ESRCH", libc::ESRCH),
  ("ETIMEDOUT", libc::ETIMEDOUT),
  ("ETXTBSY", libc::ETXTBSY),
  ("EXDEV", libc::EXDEV),
];

// The error numbers of libuv.
#[cfg(windows)]
const ERRNO: &[(&str, i32)] = &[
  ("E2BIG", 4093),
  ("EACCES", 4092),
  ("EADDRINUSE", 4091),
  ("EADDRNOTAVAIL", 4090),
  ("EAGAIN", 4088),
  ("EBADF", 4083),
  ("EBUSY", 4082),
  ("ECONNABORTED", 4079),
  ("ECONNREFUSED", 4078),
  ("ECONNRESET", 4077),
  ("EEXIST", 4075),
  ("EFBIG", 4036),
  ("EHOSTUNREACH", 4073),
  ("EINTR", 4072),
  ("EINVAL", 4071),
  ("EIO", 4070),
  ("EISDIR", 4068),
  ("ELOOP", 4067),
  ("EMFILE", 4066),
  ("EMLINK", 4032),
  ("ENAMETOOLONG", 4064),
  ("ENETUNREACH", 4062),
  ("ENFILE", 4061),
  ("ENOENT", 4058),
  ("ENOMEM", 4057),
  ("ENOSPC", 4055),
  ("ENOSYS", 4054),
  ("ENOTCONN", 4053),
  ("ENOTDIR", 4052),
  ("ENOTEMPTY", 4051),
  ("ENOTSUP", 4049),
  ("EPERM", 4048),
  ("EPIPE", 4047),
  ("EROFS", 4043),
  ("ESRCH", 4040),
  ("ETIMEDOUT", 4039),
  ("ETXTBSY", 4038),
  ("EXDEV", 4037),
];

#[cfg(unix)]
pub(crate) const SIGNALS: &[(&str, i32)] = &[
  ("SIGHUP", libc::SIGHUP),
  ("SIGINT", libc::SIGINT),
  ("SIGQUIT", libc::SIGQUIT),
  ("SIGILL", libc::SIGILL),
  ("SIGTRAP", libc::SIGTRAP),
  ("SIGABRT", libc::SIGABRT),
  ("SIGBUS", libc::SIGBUS),
  ("SIGFPE", libc::SIGFPE),
  ("SIGKILL", libc::SIGKILL),
  ("SIGUSR1", libc::SIGUSR1),
  ("SIGSEGV", libc::SIGSEGV),
  ("SIGUSR2", libc::SIGUSR2),
  ("SIGPIPE", libc::SIGPIPE),
  ("SIGALRM", libc::SIGALRM),
  ("SIGTERM", libc::SIGTERM),
  ("SIGCHLD", libc::SIGCHLD),
  ("SIGCONT", libc::SIGCONT),
  ("SIGSTOP", libc::SIGSTOP),
  ("SIGTSTP", libc::SIGTSTP),
  ("SIGTTIN", libc::SIGTTIN),
  ("SIGTTOU", libc::SIGTTOU),
  ("SIGURG", libc::SIGURG),
  ("SIGXCPU", libc::SIGXCPU),
  ("SIGXFSZ", libc::SIGXFSZ),
  ("SIGVTALRM", libc::SIGVTALRM),
  ("SIGPROF", libc::SIGPROF),
  ("SIGWINCH", libc::SIGWINCH),
  ("SIGIO", libc::SIGIO),
  ("SIGSYS", libc::SIGSYS),
];

#[cfg(windows)]
pub(crate) const SIGNALS: &[(&str, i32)] = &[
  ("SIGHUP", 1),
  ("SIGINT", 2),
  ("SIGILL", 4),
  ("SIGFPE", 8),
  ("SIGKILL", 9),
  ("SIGSEGV", 11),
  ("SIGTERM", 15),
  ("SIGBREAK", 21),
  ("SIGABRT", 22),
  ("SIGWINCH", 28),
];

pub(crate) fn code(error: &std::io::Error) -> &'static str {
  use std::io::ErrorKind::*;
  #[cfg(unix)]
  if let Some(errno) = error.raw_os_error()
    && let Some((name, _)) = ERRNO.iter().find(|(_, value)| *value == errno)
  {
    return name;
  }
  #[cfg(windows)]
  match error.raw_os_error() {
    Some(6) => return "EBADF",
    Some(10013) => return "EACCES",
    Some(10024) => return "EMFILE",
    Some(10048) => return "EADDRINUSE",
    Some(10049) => return "EADDRNOTAVAIL",
    Some(10051) => return "ENETUNREACH",
    Some(10053) => return "ECONNABORTED",
    Some(10054) => return "ECONNRESET",
    Some(10057) => return "ENOTCONN",
    Some(10060) => return "ETIMEDOUT",
    Some(10061) => return "ECONNREFUSED",
    Some(10065) => return "EHOSTUNREACH",
    _ => {}
  }
  match error.kind() {
    NotFound => "ENOENT",
    PermissionDenied => "EACCES",
    AlreadyExists => "EEXIST",
    NotADirectory => "ENOTDIR",
    IsADirectory => "EISDIR",
    DirectoryNotEmpty => "ENOTEMPTY",
    ReadOnlyFilesystem => "EROFS",
    StorageFull => "ENOSPC",
    ResourceBusy => "EBUSY",
    CrossesDevices => "EXDEV",
    InvalidInput => "EINVAL",
    BrokenPipe => "EPIPE",
    TooManyLinks => "EMLINK",
    InvalidFilename => "ENAMETOOLONG",
    FileTooLarge => "EFBIG",
    TimedOut => "ETIMEDOUT",
    Interrupted => "EINTR",
    WouldBlock => "EAGAIN",
    Unsupported => "ENOTSUP",
    OutOfMemory => "ENOMEM",
    _ => "EIO",
  }
}

pub(crate) fn errno(error: &std::io::Error) -> Option<i32> {
  #[cfg(unix)]
  return error.raw_os_error().map(|code| -code.abs());
  #[cfg(windows)]
  {
    let code = code(error);
    let (_, errno) = ERRNO.iter().find(|(name, _)| *name == code)?;
    Some(-errno)
  }
}

pub(crate) fn bad_file() -> std::io::Error {
  std::io::Error::from_raw_os_error(if cfg!(windows) { 6 } else { libc::EBADF })
}

pub(crate) fn hostname() -> String {
  #[cfg(unix)]
  {
    let mut buffer = [0u8; 256];
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } == 0 {
      let end = buffer
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(buffer.len());
      return String::from_utf8_lossy(&buffer[..end]).into_owned();
    }
  }
  std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into())
}

type Job = Box<dyn FnOnce() + Send>;
struct Pool {
  jobs: std::collections::VecDeque<Job>,
  idle: usize,
  threads: usize,
  // 0 until the first job reads `UV_THREADPOOL_SIZE`.
  size: usize,
}
static POOL: Mutex<Pool> = Mutex::new(Pool {
  jobs: std::collections::VecDeque::new(),
  idle: 0,
  threads: 0,
  size: 0,
});

// The part of `path` under `base`, empty for `base` itself. Bytes, because `Path` methods inline much code.
fn under<'a>(path: &'a Path, base: &Path) -> Option<&'a [u8]> {
  let (base, separator) = (
    base.as_os_str().as_encoded_bytes(),
    std::path::MAIN_SEPARATOR as u8,
  );
  match path.as_os_str().as_encoded_bytes().strip_prefix(base)? {
    // A root like `/` or `C:\` ends with the separator.
    rest if rest.is_empty() || base.ends_with(&[separator]) => Some(rest),
    [first, rest @ ..] if *first == separator => Some(rest),
    _ => None,
  }
}

// The pool size for a `UV_THREADPOOL_SIZE` value, read like libuv: `atoi`, then 1 to 1024.
fn pool_size(text: Option<&str>) -> usize {
  let Some(text) = text.map(str::trim_start) else {
    return 4;
  };
  let (negative, digits) = match text.as_bytes().first() {
    Some(b'-') => (true, &text[1..]),
    Some(b'+') => (false, &text[1..]),
    _ => (false, text),
  };
  let value = digits
    .bytes()
    .take_while(u8::is_ascii_digit)
    .fold(0i32, |value, digit| {
      value.wrapping_mul(10).wrapping_add(i32::from(digit - b'0'))
    });
  match (if negative {
    value.wrapping_neg()
  } else {
    value
  }) as u32
  {
    0 => 1,
    size => size.min(1024) as usize,
  }
}
static READY: std::sync::Condvar = std::sync::Condvar::new();

pub(crate) fn blocking(job: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
  let mut pool = POOL
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner);
  pool.jobs.push_back(Box::new(job));
  if pool.size == 0 {
    pool.size = pool_size(std::env::var("UV_THREADPOOL_SIZE").ok().as_deref());
  }
  if pool.idle < pool.jobs.len() && pool.threads < pool.size {
    let spawned = std::thread::Builder::new()
      .name("apps-pool".into())
      .spawn(|| {
        let mut pool = POOL
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut busy = false;
        loop {
          if let Some(job) = pool.jobs.pop_front() {
            drop(pool);
            job();
            busy = true;
            pool = POOL
              .lock()
              .unwrap_or_else(std::sync::PoisonError::into_inner);
          } else if busy {
            pool.idle += 1;
            let (next, wait) = READY
              .wait_timeout(pool, std::time::Duration::from_secs(1))
              .unwrap_or_else(std::sync::PoisonError::into_inner);
            pool = next;
            pool.idle -= 1;
            if wait.timed_out() {
              busy = false;
              #[cfg(target_os = "macos")]
              {
                drop(pool);
                crate::malloc::flush();
                pool = POOL
                  .lock()
                  .unwrap_or_else(std::sync::PoisonError::into_inner);
              }
            }
          } else {
            pool.idle += 1;
            pool = READY
              .wait(pool)
              .unwrap_or_else(std::sync::PoisonError::into_inner);
            pool.idle -= 1;
          }
        }
      });
    match spawned {
      Ok(_) => pool.threads += 1,
      Err(error) if pool.threads == 0 => {
        pool.jobs.pop_back();
        return Err(error);
      }
      Err(_) => {}
    }
  }
  READY.notify_one();
  Ok(())
}

pub(crate) struct State {
  pub(crate) files: Arc<Files>,
  next: u64,
  sender: mpsc::Sender<crate::jsc::payload::Payload>,
  receiver: mpsc::Receiver<crate::jsc::payload::Payload>,
  watcher: Option<notify::RecommendedWatcher>,
  // The ID, canonical path and recursive flag of each `fs.watch()`, which the watcher thread reads.
  watches: Arc<Mutex<Vec<(u64, std::path::PathBuf, bool)>>>,
  // The paths that the OS watches, and whether recursively, sorted by their bytes.
  applied: Vec<(std::path::PathBuf, bool)>,
  hashers: HashMap<u64, Hasher>,
  codecs: HashMap<u64, (Codec, bool)>,
  pub(crate) children: child_process::State,
  pub(crate) pty: pty::State,
  // Whether this context gets the signals of the process.
  #[cfg(unix)]
  signals: bool,
}
impl Default for State {
  fn default() -> Self {
    let (sender, receiver) = mpsc::channel();
    Self {
      files: Arc::default(),
      next: 0,
      sender,
      receiver,
      watcher: None,
      watches: Arc::default(),
      applied: Vec::new(),
      hashers: HashMap::new(),
      codecs: HashMap::new(),
      children: child_process::State::default(),
      pty: pty::State::default(),
      #[cfg(unix)]
      signals: false,
    }
  }
}
impl State {
  pub(crate) fn call(&mut self, op: &str, args: &mut Value) -> Result<Value> {
    match op {
      "poll" => {
        let mut events = Vec::new();
        for event in self.receiver.try_iter() {
          events.push(event.into_value());
          if events.len() == 256 {
            crate::jsc::Waker::current().wake();
            break;
          }
        }
        Ok(json!(events))
      }
      "async" => {
        self.next += 1;
        let id = self.next;
        let op = args[0].as_str().context("Expected operation")?.to_owned();
        let payload = crate::jsc::payload::Payload::snapshot(args[1].take());
        let (files, sender, wake) = (
          self.files.clone(),
          self.sender.clone(),
          crate::jsc::Waker::current(),
        );
        blocking(move || {
          let result = crate::jsc::payload::Payload::capture(payload.buffers, || {
            match files.call(&op, &payload.value) {
              Ok(value) => json!({"id":id,"value":value}),
              Err(error) => {
                json!({"id":id,"error":error.to_string(),"code":error.downcast_ref::<std::io::Error>().map(code)})
              }
            }
          });
          if sender.send(result).is_ok() {
            wake.wake();
          }
        })?;
        Ok(json!(id))
      }
      "watch" => {
        self.next += 1;
        let id = self.next;
        // The path is checked here, so a missing path throws in `fs.watch()`. The OS watches change in "watch.commit".
        let base = std::fs::canonicalize(args[0].as_str().context("Expected watch path")?)?;
        // The list stays sorted by the bytes of the paths, so "watch.commit" needs no sort.
        let mut watches = self
          .watches
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = watches.partition_point(|watch| {
          watch.1.as_os_str().as_encoded_bytes() <= base.as_os_str().as_encoded_bytes()
        });
        watches.insert(at, (id, base, args[1]["recursive"] == true));
        Ok(json!(id))
      }
      "watch.commit" => {
        // The OS gets one watch per path, recursive when one watch of the path is, and none under a recursive watch.
        // The lists are sorted by the bytes of their paths, as the list of watches is.
        let order = |a: &std::path::PathBuf, b: &std::path::PathBuf| {
          a.as_os_str()
            .as_encoded_bytes()
            .cmp(b.as_os_str().as_encoded_bytes())
        };
        let mut wanted: Vec<(std::path::PathBuf, bool)> = self
          .watches
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner)
          .iter()
          .map(|(_, base, recursive)| (base.clone(), *recursive))
          .collect();
        wanted.dedup_by(|next, kept| {
          next.0.as_os_str() == kept.0.as_os_str() && {
            kept.1 |= next.1;
            true
          }
        });
        let deep: Vec<_> = wanted
          .iter()
          .filter(|watch| watch.1)
          .map(|watch| watch.0.clone())
          .collect();
        wanted.retain(|(path, _)| {
          !deep
            .iter()
            .any(|root| under(path, root).is_some_and(|rest| !rest.is_empty()))
        });
        if wanted.is_empty() {
          // The watcher thread takes the list lock, and dropping the watcher waits for that thread.
          (self.watcher, self.applied) = (None, Vec::new());
          return Ok(Value::Null);
        }
        let find = |list: &[(std::path::PathBuf, bool)], path: &std::path::PathBuf| {
          list
            .binary_search_by(|entry| order(&entry.0, path))
            .ok()
            .map(|index| list[index].1)
        };
        if self.watcher.is_some() && self.applied == wanted {
          return Ok(Value::Null);
        }
        let previous = std::mem::take(&mut self.applied);
        if self.watcher.is_none() {
          let (watches, sender, wake) = (
            self.watches.clone(),
            self.sender.clone(),
            crate::jsc::Waker::current(),
          );
          #[cfg(target_os = "macos")]
          let mut last: Option<(std::path::PathBuf, std::time::Instant)> = None;
          self.watcher = Some(notify::recommended_watcher(
            move |event: notify::Result<notify::Event>| {
              let (paths, error) = match &event {
                Ok(event) => (&event.paths, None),
                Err(error) => (&error.paths, Some(error.to_string())),
              };
              // FSEvents gives one change as several events in a row, and once for each root that holds it.
              #[cfg(target_os = "macos")]
              if let Some(path) = paths.first().filter(|_| error.is_none()) {
                let now = std::time::Instant::now();
                if last.as_ref().is_some_and(|(seen, at)| {
                  seen.as_os_str() == path.as_os_str()
                    && now - *at < std::time::Duration::from_millis(1)
                }) {
                  return;
                }
                last = Some((path.clone(), now));
              }
              let watches = watches
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
              let mut sent = false;
              for (id, base, recursive) in watches.iter() {
                let names: Vec<_> = paths
                  .iter()
                  .filter_map(|path| {
                    let rest = under(path, base)?;
                    let separator = std::path::MAIN_SEPARATOR as u8;
                    if !*recursive && rest.contains(&separator) {
                      return None;
                    }
                    // A watch of a file names the file.
                    let name = match rest {
                      [] => path
                        .as_os_str()
                        .as_encoded_bytes()
                        .rsplit(|byte| *byte == separator)
                        .next()?,
                      rest => rest,
                    };
                    Some(String::from_utf8_lossy(name).into_owned())
                  })
                  .collect();
                if names.is_empty() && !(error.is_some() && paths.is_empty()) {
                  continue;
                }
                let value = match (&event, &error) {
                  (Ok(event), _) => {
                    json!({"id":id,"watch":true,"event":if event.kind.is_modify(){"change"}else{"rename"},"paths":names})
                  }
                  (_, error) => json!({"id":id,"watch":true,"error":error}),
                };
                sent |= sender.send(value.into()).is_ok();
              }
              if sent {
                wake.wake();
              }
            },
          )?);
        }
        let Some(watcher) = &mut self.watcher else {
          return Ok(Value::Null);
        };
        let mut failed = Vec::new();
        let mut applied = Vec::with_capacity(wanted.len());
        let mut paths = watcher.paths_mut();
        for (path, recursive) in &previous {
          if find(&wanted, path) != Some(*recursive) {
            let _ = paths.remove(path);
          }
        }
        let mode = |recursive| {
          if recursive {
            RecursiveMode::Recursive
          } else {
            RecursiveMode::NonRecursive
          }
        };
        for (path, recursive) in wanted {
          if find(&previous, &path) == Some(recursive) {
            applied.push((path, recursive));
            continue;
          }
          match paths.add(&path, mode(recursive)) {
            Ok(()) => applied.push((path, recursive)),
            Err(error) => {
              // A failed change of mode keeps the old watch of the path.
              if let Some(old) = find(&previous, &path).filter(|old| *old != recursive)
                && paths.add(&path, mode(old)).is_ok()
              {
                applied.push((path.clone(), old));
              }
              failed.push((path, error.to_string()));
            }
          }
        }
        self.applied = applied;
        if let Err(error) = paths.commit() {
          self.applied.clear();
          failed.push((std::path::PathBuf::new(), error.to_string()));
        }
        for (path, error) in failed {
          for (id, ..) in self
            .watches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|watch| path.as_os_str().is_empty() || under(&watch.1, &path).is_some())
          {
            let _ = self
              .sender
              .send(json!({"id":id,"watch":true,"error":error}).into());
          }
          crate::jsc::Waker::current().wake();
        }
        Ok(Value::Null)
      }
      "hash.new" | "hash.copy" => {
        let hasher = if op == "hash.new" {
          let key = (!args[1].is_null()).then(|| bytes(&args[1])).transpose()?;
          Hasher::new(args[0].as_str().context("Expected digest")?, key)?
        } else {
          self
            .hashers
            .get(&args[0].as_u64().context("Expected hash ID")?)
            .context("Hash is finalized")?
            .clone()
        };
        self.next += 1;
        self.hashers.insert(self.next, hasher);
        Ok(json!(self.next))
      }
      "hash.update" => {
        self
          .hashers
          .get_mut(&args[0].as_u64().context("Expected hash ID")?)
          .context("Hash is finalized")?
          .update(bytes(&args[1])?);
        Ok(Value::Null)
      }
      "hash.digest" => Ok(crate::jsc::payload::write(
        self
          .hashers
          .remove(&args[0].as_u64().context("Expected hash ID")?)
          .context("Hash is finalized")?
          .digest(),
      )),
      "hash.free" => {
        self
          .hashers
          .remove(&args[0].as_u64().context("Expected hash ID")?);
        Ok(Value::Null)
      }
      "zlib.new" => {
        let dictionary = (!args[4].is_null()).then(|| bytes(&args[4])).transpose()?;
        let codec = Codec::new(
          args[0].as_str().unwrap_or(""),
          args[1] == true,
          args[2].as_i64(),
          args[3].as_u64(),
          dictionary,
        )?;
        self.next += 1;
        self.codecs.insert(self.next, (codec, false));
        Ok(json!(self.next))
      }
      "zlib.write" => {
        let (codec, ended) = self
          .codecs
          .get_mut(&args[0].as_u64().context("Expected zlib ID")?)
          .context("Zlib stream is closed")?;
        let (output, read) = codec.write(
          bytes(&args[1])?,
          args[2].as_u64().unwrap_or(0),
          ended,
          args[3].as_u64().unwrap_or(16384) as usize,
        )?;
        Ok(json!({"bytes":crate::jsc::payload::write(output),"ended":*ended,"read":read}))
      }
      "zlib.params" => {
        if let Some((Codec::Encode(encoder), _)) = self
          .codecs
          .get_mut(&args[0].as_u64().context("Expected zlib ID")?)
        {
          // zlib-rs cannot switch to a level with another match strategy mid-stream, so such a change keeps the old level.
          let _ = encoder.set_level(flate2::Compression::new(
            args[1].as_u64().filter(|level| *level <= 9).unwrap_or(6) as u32,
          ));
        }
        Ok(Value::Null)
      }
      "zlib.crc32" => {
        let mut hasher = crc32fast::Hasher::new_with_initial(args[1].as_u64().unwrap_or(0) as u32);
        hasher.update(crate::jsc::payload::slice(&args[0]).context("Expected bytes")??);
        Ok(json!(hasher.finalize()))
      }
      "zlib.free" => {
        self
          .codecs
          .remove(&args[0].as_u64().context("Expected zlib ID")?);
        Ok(Value::Null)
      }
      // `process.env.UV_THREADPOOL_SIZE` sets the size until the pool starts, as in Node.
      "pool" => {
        let mut pool = POOL
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool.threads == 0 {
          pool.size = pool_size(args[0].as_str());
        }
        Ok(Value::Null)
      }
      "loop" => {
        let (start, _, idle) = crate::jsc::IDLE.with(std::cell::Cell::get);
        Ok(start.map_or(Value::Null, |start| {
          json!([
            idle.as_secs_f64() * 1000.,
            start.elapsed().as_secs_f64() * 1000.
          ])
        }))
      }
      "signal.watch" => {
        #[cfg(unix)]
        {
          use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
          type Subscriber = (
            mpsc::Sender<crate::jsc::payload::Payload>,
            crate::jsc::Waker,
          );
          struct Watch {
            subscribers: Vec<Subscriber>,
            // The disposition before the first install, like SIG_IGN for SIGPIPE, with its flags.
            previous: [Option<libc::sigaction>; 32],
          }
          // The handler may only write to a non-blocking pipe; a thread turns each byte into a `signal` event.
          static PIPE: AtomicI32 = AtomicI32::new(-1);
          static WATCH: Mutex<Watch> = Mutex::new(Watch {
            subscribers: Vec::new(),
            previous: [None; 32],
          });
          extern "C" fn caught(signal: libc::c_int) {
            // The interrupted code can still read errno, so the write must not change it.
            #[cfg(target_os = "macos")]
            let errno = unsafe { libc::__error() };
            #[cfg(not(target_os = "macos"))]
            let errno = unsafe { libc::__errno_location() };
            unsafe {
              let saved = *errno;
              libc::write(PIPE.load(Relaxed), [signal as u8].as_ptr().cast(), 1);
              *errno = saved;
            }
          }
          let name = args[0].as_str().context("Expected signal name")?;
          let signal = SIGNALS
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, signal)| *signal)
            .filter(|signal| ![libc::SIGKILL, libc::SIGSTOP].contains(signal))
            .with_context(|| format!("Can't listen for {name}"))?;
          let mut watch = WATCH.lock().unwrap();
          if args[1] == false {
            if let Some(action) = watch.previous[signal as usize].take() {
              unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) };
            }
            return Ok(Value::Null);
          }
          if PIPE.load(Relaxed) < 0 {
            let mut fds = [0; 2];
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
              return Err(std::io::Error::last_os_error().into());
            }
            unsafe {
              libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC);
              libc::fcntl(fds[1], libc::F_SETFD, libc::FD_CLOEXEC);
              libc::fcntl(fds[1], libc::F_SETFL, libc::O_NONBLOCK);
            }
            std::thread::Builder::new()
              .name("apps-signal".into())
              .spawn(move || {
                let mut byte = 0u8;
                loop {
                  match unsafe { libc::read(fds[0], (&raw mut byte).cast(), 1) } {
                    0 => break,
                    1 => {
                      let Some((name, _)) = SIGNALS
                        .iter()
                        .find(|(_, signal)| *signal == i32::from(byte))
                      else {
                        continue;
                      };
                      WATCH.lock().unwrap().subscribers.retain(|(sender, wake)| {
                        let open = sender
                          .send(json!({"signal":name,"number":byte}).into())
                          .is_ok();
                        wake.wake();
                        open
                      });
                      #[cfg(target_os = "macos")]
                      if i32::from(byte) == libc::SIGWINCH {
                        crate::malloc::flush();
                      }
                    }
                    _ => {}
                  }
                }
              })?;
            PIPE.store(fds[1], Relaxed);
          }
          let previous = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = caught as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            let mut previous = std::mem::zeroed();
            libc::sigaction(signal, &action, &mut previous);
            previous
          };
          watch.previous[signal as usize].get_or_insert(previous);
          if !std::mem::replace(&mut self.signals, true) {
            watch
              .subscribers
              .push((self.sender.clone(), crate::jsc::Waker::current()));
          }
        }
        Ok(Value::Null)
      }
      "unwatch" => {
        let id = args[0].as_u64().context("Expected watch ID")?;
        self
          .watches
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner)
          .retain(|watch| watch.0 != id);
        Ok(Value::Null)
      }
      _ => self.files.call(op, args),
    }
  }
}

#[cfg(all(test, unix))]
mod tests {
  #[test]
  fn exits_are_seen_without_a_thread_for_each_child() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut children = Vec::new();
    for _ in 0..3 {
      let child = std::process::Command::new("/bin/sh")
        .args(["-c", "exit 3"])
        .spawn()
        .unwrap();
      let sender = sender.clone();
      super::on_exit(child.id(), move || sender.send(()).unwrap()).unwrap();
      children.push(child);
    }
    for _ in &children {
      receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    }
    // The children stay to their owner to reap.
    for mut child in children {
      assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(3));
    }
    // A child that has already exited calls at once.
    let mut child = std::process::Command::new("/bin/sh")
      .args(["-c", "exit 0"])
      .spawn()
      .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let sender = sender.clone();
    super::on_exit(child.id(), move || sender.send(()).unwrap()).unwrap();
    receiver
      .recv_timeout(std::time::Duration::from_secs(5))
      .unwrap();
    child.wait().unwrap();
  }
}
