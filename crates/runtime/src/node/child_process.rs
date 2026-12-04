use crate::jsc::Waker;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
  collections::HashMap,
  io::{self, Read, Write},
  process::{Child, Command, ExitStatus, Stdio},
  sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender},
  },
  time::{Duration, Instant},
};

enum Event {
  Data(&'static str, Vec<u8>),
  End(&'static str),
  Error(&'static str, io::Error),
  Written(&'static str, u32),
  Finish(&'static str),
  Exit,
}

type Writes = Sender<Option<Vec<u8>>>;

#[cfg(unix)]
type Pipe = std::os::fd::OwnedFd;
#[cfg(windows)]
type Pipe = Box<dyn Read + Send>;

enum Input {
  // Most children get no input, so the writer thread starts with the first write. Without bytes this closes the pipe.
  Idle(Box<dyn FnOnce(Option<Vec<u8>>) -> io::Result<Writes> + Send>),
  Open(Writes),
}

struct Process {
  child: Option<Child>,
  inputs: Vec<(&'static str, Input)>,
  // Inputs that closed without a writer thread, for their `finish` events.
  finished: Vec<&'static str>,
  exited: Arc<AtomicBool>,
  events: Receiver<Event>,
  readers: Vec<(&'static str, Arc<AtomicU8>, Resume)>,
  // Readers on the network thread wait here while the event queue is full.
  drained: Arc<Drained>,
  status: Option<ExitStatus>,
  open_streams: usize,
  spawned: bool,
  signal: Option<String>,
  detached: bool,
  unreferenced: bool,
}

impl Process {
  fn new(child: Option<Child>, events: Receiver<Event>, detached: bool) -> Self {
    Self {
      child,
      inputs: Vec::new(),
      finished: Vec::new(),
      exited: Arc::default(),
      events,
      readers: Vec::new(),
      drained: Arc::default(),
      status: None,
      open_streams: 0,
      spawned: false,
      signal: None,
      detached,
      unreferenced: false,
    }
  }

  fn reap(&mut self) -> io::Result<()> {
    if let Some(child) = &mut self.child {
      let status = child.wait()?;
      self.exit(status);
    }
    Ok(())
  }

  fn exit(&mut self, status: ExitStatus) {
    #[cfg(unix)]
    {
      use std::os::unix::process::ExitStatusExt;
      self.signal = status.signal().map(|signal| {
        crate::node::SIGNALS
          .iter()
          .find(|(_, number)| *number == signal)
          .map_or_else(|| format!("SIG{signal}"), |(name, _)| (*name).into())
      });
    }
    self.status = Some(status);
    for (name, input) in std::mem::take(&mut self.inputs) {
      self.close(name, input);
    }
  }

  fn close(&mut self, name: &'static str, input: Input) {
    match input {
      Input::Idle(start) => {
        let _ = start(None);
        self.open_streams -= 1;
        self.finished.push(name);
      }
      Input::Open(writes) => {
        let _ = writes.send(None);
      }
    }
  }

  fn code(&self) -> Option<i32> {
    self
      .status
      .filter(|_| self.signal.is_none())
      .and_then(|status| status.code())
  }
}

// Stdout, stderr, and the code and errno of an error that stopped a synchronous run.
type Output = (Vec<u8>, Vec<u8>, Option<(&'static str, i32)>);

const PAUSED: u8 = 1;
const CLOSED: u8 = 2;

// Wakes a reader after its gate changed.
enum Resume {
  Thread(std::thread::Thread),
  #[cfg(unix)]
  Task(Arc<tokio::sync::Notify>),
}

impl Resume {
  fn resume(&self) {
    match self {
      Self::Thread(thread) => thread.unpark(),
      #[cfg(unix)]
      Self::Task(notify) => notify.notify_waiters(),
    }
  }
}

#[derive(Default)]
struct Drained {
  notify: tokio::sync::Notify,
  dropped: AtomicBool,
}

impl Drained {
  // Queues an event without blocking the network thread. Returns false when nobody reads the queue anymore.
  #[cfg(unix)]
  async fn send(&self, sender: &SyncSender<Event>, mut event: Event) -> bool {
    loop {
      let notified = self.notify.notified();
      tokio::pin!(notified);
      notified.as_mut().enable();
      match sender.try_send(event) {
        Ok(()) => return true,
        Err(mpsc::TrySendError::Full(back)) if !self.dropped.load(Ordering::Acquire) => {
          event = back;
          notified.await;
        }
        Err(_) => return false,
      }
    }
  }
}

impl Drop for Process {
  fn drop(&mut self) {
    self.inputs.clear();
    for (_, state, reader) in &self.readers {
      state.store(CLOSED, Ordering::Release);
      reader.resume();
    }
    self.drained.dropped.store(true, Ordering::Release);
    self.drained.notify.notify_waiters();
    if self.status.is_none()
      && let Some(mut child) = self.child.take()
    {
      if self.detached && self.unreferenced {
        // Nothing reaps the child after this, so it would stay a zombie.
        let _ = std::thread::Builder::new()
          .name("apps-exit".into())
          .spawn(move || child.wait());
      } else {
        let _ = child.kill();
        let _ = child.wait();
      }
    }
  }
}

fn error_value(error: &io::Error) -> Value {
  json!({
      "message": error.to_string(),
      "code": crate::node::code(error),
      "errno": crate::node::errno(error),
  })
}

impl Process {
  fn pipe_in<W: Write + Send + 'static>(
    &mut self,
    name: &'static str,
    mut pipe: W,
    sender: &SyncSender<Event>,
    wake: &Waker,
    close: fn(W),
  ) {
    self.open_streams += 1;
    let (sender, wake) = (sender.clone(), wake.clone());
    let start = move |first: Option<Vec<u8>>| {
      let (input, writes) = mpsc::channel::<Option<Vec<u8>>>();
      let Some(first) = first else {
        close(pipe);
        return Ok(input);
      };
      let _ = input.send(Some(first));
      std::thread::Builder::new()
        .name(format!("apps-{name}"))
        .spawn(move || {
          while let Ok(Some(mut bytes)) = writes.recv() {
            // A burst of small writes, like IPC messages, costs one write, one event and one wake.
            let (mut count, mut open) = (1, true);
            while open && bytes.len() < 1 << 20 {
              match writes.try_recv() {
                Ok(Some(more)) => {
                  bytes.extend_from_slice(&more);
                  count += 1;
                }
                Ok(None) => open = false,
                Err(_) => break,
              }
            }
            if let Err(error) = pipe.write_all(&bytes) {
              let _ = sender.send(Event::Error(name, error));
              break;
            }
            if sender.send(Event::Written(name, count)).is_err() {
              return;
            }
            wake.wake();
            if !open {
              break;
            }
          }
          close(pipe);
          if sender.send(Event::Finish(name)).is_ok() {
            wake.wake();
          }
        })?;
      Ok(input)
    };
    self.inputs.push((name, Input::Idle(Box::new(start))));
  }

  fn pipe_out(
    &mut self,
    sender: &SyncSender<Event>,
    wake: &Waker,
    #[cfg(unix)] pipes: Vec<(&'static str, std::os::unix::net::UnixStream)>,
    outputs: Vec<(&'static str, Pipe)>,
  ) -> io::Result<()> {
    #[cfg(unix)]
    for (name, pipe) in pipes {
      self.read_task(name, pipe.try_clone()?.into(), true, sender, wake)?;
      self.pipe_in(name, pipe, sender, wake, |pipe| {
        let _ = pipe.shutdown(std::net::Shutdown::Write);
      });
    }
    for (name, pipe) in outputs {
      #[cfg(unix)]
      self.read_task(name, pipe, false, sender, wake)?;
      #[cfg(windows)]
      self.read_thread(name, pipe, sender, wake)?;
    }
    Ok(())
  }

  // Windows pipes can't wait on the network thread, and the standard input of this process is shared with others,
  // so it can't become non-blocking.
  fn read_thread(
    &mut self,
    name: &'static str,
    mut pipe: Box<dyn Read + Send>,
    sender: &SyncSender<Event>,
    wake: &Waker,
  ) -> io::Result<()> {
    self.open_streams += 1;
    let (sender, wake) = (sender.clone(), wake.clone());
    let state = Arc::new(AtomicU8::new(0));
    let gate = state.clone();
    let reader = std::thread::Builder::new()
      .name(format!("apps-{name}"))
      .spawn(move || {
        let mut bytes = [0; 16384];
        loop {
          while gate.load(Ordering::Acquire) == PAUSED {
            std::thread::park();
          }
          if gate.load(Ordering::Acquire) == CLOSED {
            break;
          }
          match pipe.read(&mut bytes) {
            Ok(0) => break,
            Ok(_) if gate.load(Ordering::Acquire) == CLOSED => break,
            Ok(size) => {
              if sender
                .send(Event::Data(name, bytes[..size].to_vec()))
                .is_err()
              {
                return;
              }
              wake.wake();
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
              let _ = sender.send(Event::Error(name, error));
              break;
            }
          }
        }
        drop(pipe);
        if sender.send(Event::End(name)).is_ok() {
          wake.wake();
        }
      })?;
    self
      .readers
      .push((name, state, Resume::Thread(reader.thread().clone())));
    Ok(())
  }

  // Reads a pipe on the network thread. A socket shares its file with the writer thread, so it reads with
  // `MSG_DONTWAIT` and stays blocking for that thread. A pipe of the child belongs to this reader alone.
  #[cfg(unix)]
  fn read_task(
    &mut self,
    name: &'static str,
    pipe: std::os::fd::OwnedFd,
    socket: bool,
    sender: &SyncSender<Event>,
    wake: &Waker,
  ) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let fd = pipe.as_raw_fd();
    if !socket {
      let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
      if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
      }
    }
    let runtime = crate::web::network().map_err(io::Error::other)?;
    let _guard = runtime.enter();
    // SAFETY: the `AsyncFd` owns the descriptor, so it stays open while it is registered.
    let pipe = unsafe {
      tokio::io::unix::AsyncFd::register_with_interest(pipe, tokio::io::Interest::READABLE)
    }?;
    self.open_streams += 1;
    let state = Arc::new(AtomicU8::new(0));
    let resume = Arc::new(tokio::sync::Notify::new());
    let (gate, resumed, drained) = (state.clone(), resume.clone(), self.drained.clone());
    let (sender, wake) = (sender.clone(), wake.clone());
    runtime.spawn(crate::web::boxed(async move {
      let mut bytes = vec![0; 16384];
      loop {
        let notified = resumed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        match gate.load(Ordering::Acquire) {
          CLOSED => break,
          PAUSED => {
            notified.await;
            continue;
          }
          _ => {}
        }
        let read = tokio::select! {
          _ = &mut notified => continue,
          ready = pipe.readable() => match ready {
            Ok(mut ready) => match ready.try_io(|pipe| {
              let (at, size) = (bytes.as_mut_ptr().cast(), bytes.len());
              let read = unsafe {
                if socket {
                  libc::recv(pipe.as_raw_fd(), at, size, libc::MSG_DONTWAIT)
                } else {
                  libc::read(pipe.as_raw_fd(), at, size)
                }
              };
              usize::try_from(read).map_err(|_| io::Error::last_os_error())
            }) {
              Ok(read) => read,
              Err(_) => continue,
            },
            Err(error) => Err(error),
          },
        };
        match read {
          Ok(0) => break,
          Ok(_) if gate.load(Ordering::Acquire) == CLOSED => break,
          Ok(size) => {
            if !drained
              .send(&sender, Event::Data(name, bytes[..size].to_vec()))
              .await
            {
              return;
            }
            wake.wake();
          }
          Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
          Err(error) => {
            drained.send(&sender, Event::Error(name, error)).await;
            break;
          }
        }
      }
      drop(pipe);
      if drained.send(&sender, Event::End(name)).await {
        wake.wake();
      }
    }));
    self.readers.push((name, state, Resume::Task(resume)));
    Ok(())
  }

  // An error of the spawn itself is the inner result, for the `error` event.
  fn spawn(args: &Value) -> Result<io::Result<(Self, u32)>> {
    let command = args[0].as_str().context("Expected command")?;
    let arguments: Vec<String> = serde_json::from_value(args[1].clone())?;
    let options = &args[2];
    let mut builder = Command::new(command);
    #[cfg(unix)]
    let mut builder_ends = Vec::new();
    builder.args(&arguments);
    #[cfg(unix)]
    if options["detached"] == true {
      use std::os::unix::process::CommandExt;
      builder.process_group(0);
    }
    #[cfg(windows)]
    if options["windowsHide"] == true {
      use std::os::windows::process::CommandExt;
      builder.creation_flags(0x08000000);
    }
    if let Some(cwd) = options["cwd"].as_str() {
      builder.current_dir(cwd);
    }
    if let Some(env) = options["env"].as_object() {
      builder.env_clear();
      for (name, value) in env {
        builder.env(
          name,
          value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned),
        );
      }
    }
    // Without the setting, a child of this executable starts once more to set it.
    #[cfg(target_os = "macos")]
    if std::env::current_exe().is_ok_and(|exe| exe.as_os_str() == command) {
      builder.env("MallocSpaceEfficient", "1");
    }
    #[cfg(unix)]
    {
      use std::os::unix::process::CommandExt;
      if let Some(argv0) = options["argv0"].as_str() {
        builder.arg0(argv0);
      }
      if let Some(uid) = options["uid"].as_u64() {
        builder.uid(u32::try_from(uid)?);
      }
      if let Some(gid) = options["gid"].as_u64() {
        builder.gid(u32::try_from(gid)?);
      }
    }
    #[cfg(not(unix))]
    ensure!(
      options["uid"].is_null() && options["gid"].is_null(),
      "The uid and gid options are not supported on Windows"
    );
    for index in 0..3 {
      let stdio = match &options["stdio"][index] {
        Value::Null => Stdio::piped(),
        Value::String(kind) if kind == "pipe" => Stdio::piped(),
        Value::String(kind) if kind == "ignore" => Stdio::null(),
        Value::String(kind) if kind == "inherit" => Stdio::inherit(),
        fd if fd.as_u64() == Some(index as u64) => Stdio::inherit(),
        fd if fd == 1 => Stdio::from(io::stdout()),
        fd if fd == 2 => Stdio::from(io::stderr()),
        _ => bail!("Unsupported stdio option"),
      };
      match index {
        0 => builder.stdin(stdio),
        1 => builder.stdout(stdio),
        _ => builder.stderr(stdio),
      };
    }
    // Child ends are raised above the fds they become, so one `dup2` can't overwrite another end.
    #[cfg(unix)]
    let mut pipes = Vec::new();
    #[cfg(unix)]
    {
      use std::os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
      };
      let mut ends = Vec::new();
      for (index, kind) in options["stdio"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .skip(3)
      {
        if kind == "pipe" {
          let (parent, child) = UnixStream::pair()?;
          let raised =
            unsafe { libc::fcntl(child.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 64 + index as i32) };
          ensure!(raised >= 0, "Cannot create a stdio pipe");
          ends.push((index as i32, unsafe { OwnedFd::from_raw_fd(raised) }));
          // Stream names live as long as the process, so each index gets one name.
          static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
          let mut names = NAMES.lock().unwrap_or_else(|error| error.into_inner());
          while names.len() <= index {
            let name = format!("fd{}", names.len());
            names.push(Box::leak(name.into_boxed_str()));
          }
          pipes.push((names[index], parent));
        }
      }
      if !ends.is_empty() {
        let targets: Vec<_> = ends
          .iter()
          .map(|(index, end)| (*index, end.as_raw_fd()))
          .collect();
        unsafe {
          builder.pre_exec(move || {
            for &(target, end) in &targets {
              if libc::dup2(end, target) < 0 {
                return Err(io::Error::last_os_error());
              }
            }
            Ok(())
          });
        }
        // The child ends stay open until `spawn` below, then close in this process.
        builder_ends = ends;
      }
    }
    let wake = Waker::current();
    let mut child = match builder.spawn() {
      Ok(child) => child,
      Err(error) => {
        wake.wake();
        return Ok(Err(error));
      }
    };
    #[cfg(unix)]
    drop(std::mem::take(&mut builder_ends));
    let (sender, receiver) = mpsc::sync_channel(8);
    #[cfg(unix)]
    let outputs: [Option<(&'static str, Pipe)>; 2] = [
      child.stdout.take().map(|out| ("stdout", out.into())),
      child.stderr.take().map(|out| ("stderr", out.into())),
    ];
    #[cfg(windows)]
    let outputs: [Option<(&'static str, Pipe)>; 2] = [
      child
        .stdout
        .take()
        .map(|out| ("stdout", Box::new(out) as _)),
      child
        .stderr
        .take()
        .map(|out| ("stderr", Box::new(out) as _)),
    ];
    let outputs: Vec<_> = outputs.into_iter().flatten().collect();
    let stdin = child.stdin.take();
    #[cfg(unix)]
    let exit = child.id();
    #[cfg(windows)]
    let exit = {
      use std::os::windows::io::AsHandle;
      child.as_handle().try_clone_to_owned()?
    };
    let pid = child.id();
    let mut process = Self::new(Some(child), receiver, options["detached"] == true);
    process.pipe_out(
      &sender,
      &wake,
      #[cfg(unix)]
      pipes,
      outputs,
    )?;
    let (exited, flag, waker) = (sender.clone(), process.exited.clone(), wake.clone());
    // This runs on the network thread, which must not wait for a full queue. The flag tells the exit then.
    crate::node::on_exit(exit, move || {
      flag.store(true, Ordering::Release);
      let _ = exited.try_send(Event::Exit);
      waker.wake();
    })?;
    if let Some(pipe) = stdin {
      process.pipe_in("stdin", pipe, &sender, &wake, drop);
    }
    wake.wake();
    Ok(Ok((process, pid)))
  }

  #[cfg(unix)]
  fn channel(fd: i32) -> Result<Option<Self>> {
    use std::os::{fd::FromRawFd, unix::net::UnixStream};
    // Workers of main see the same variable, so only the first context takes the descriptor.
    static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if TAKEN.swap(true, Ordering::AcqRel)
      || unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0
    {
      return Ok(None);
    }
    let (sender, receiver) = mpsc::sync_channel(8);
    let mut process = Self::new(None, receiver, false);
    let stream = unsafe { UnixStream::from_raw_fd(fd) };
    process.pipe_out(
      &sender,
      &Waker::current(),
      vec![("ipc", stream)],
      Vec::new(),
    )?;
    Ok(Some(process))
  }

  // Pauses, resumes or closes the reader of an output stream.
  fn gate(&self, stream: &Value, next: u8) {
    if let Some((_, state, reader)) = self.readers.iter().find(|(name, ..)| stream == *name) {
      let _ = state.try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
        (current != CLOSED).then_some(next)
      });
      reader.resume();
    }
  }

  // Writes to an input stream, or ends it without bytes.
  fn send(&mut self, name: &str, bytes: Option<&Value>) -> Result<()> {
    let index = self
      .inputs
      .iter()
      .position(|(stream, _)| *stream == name)
      .context(if name == "stdin" {
        "Child stdin is closed"
      } else {
        "Child stream is closed"
      })?;
    let (name, input) = self.inputs.remove(index);
    match (input, bytes) {
      (input, None) => self.close(name, input),
      (Input::Open(writes), Some(bytes)) => {
        writes.send(Some(crate::node::bytes(bytes)?.to_vec()))?;
        self.inputs.push((name, Input::Open(writes)));
      }
      (Input::Idle(start), Some(bytes)) => match start(Some(crate::node::bytes(bytes)?.to_vec())) {
        Ok(writes) => self.inputs.push((name, Input::Open(writes))),
        Err(error) => {
          self.open_streams -= 1;
          self.finished.push(name);
          return Err(error.into());
        }
      },
    }
    Ok(())
  }

  #[cfg(unix)]
  fn flush(&mut self, stream: &Value) -> Result<()> {
    if let Some(index) = self.inputs.iter().position(|(name, _)| stream == *name) {
      let Input::Open(writes) = self.inputs.remove(index).1 else {
        return Ok(());
      };
      writes.send(None)?;
      // A parent that stops reading must not keep this process from exiting.
      let deadline = Instant::now() + Duration::from_secs(1);
      while let Ok(event) = {
        self.drained.notify.notify_waiters();
        self
          .events
          .recv_timeout(deadline.saturating_duration_since(Instant::now()))
      } {
        if matches!(event, Event::Finish(_)) {
          break;
        }
      }
    }
    Ok(())
  }

  fn kill(&mut self, signal: &str) -> Result<bool> {
    let (Some(child), None) = (&mut self.child, self.status) else {
      return Ok(false);
    };
    #[cfg(unix)]
    {
      let number = crate::node::SIGNALS
        .iter()
        .find(|(name, _)| *name == signal)
        .with_context(|| format!("Unknown signal: {signal}"))?
        .1;
      // Only signal a child that this context owns and has not reaped.
      if unsafe { libc::kill(child.id() as libc::pid_t, number) } != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
          return Ok(false);
        }
        return Err(error.into());
      }
    }
    #[cfg(not(unix))]
    {
      ensure!(
        matches!(signal, "SIGTERM" | "SIGKILL" | "SIGINT"),
        "Unsupported signal: {signal}"
      );
      child.kill()?;
      self.signal = Some(signal.into());
    }
    Ok(true)
  }

  // Adds the events of this process. Returns whether it closed.
  fn poll(&mut self, id: u64, events: &mut Vec<Value>) -> Result<bool> {
    if !self.spawned {
      self.spawned = true;
      events.push(json!({"id": id, "event": "spawn"}));
    }
    self.drained.notify.notify_waiters();
    for (index, event) in self.events.try_iter().take(8).enumerate() {
      if index == 7 {
        Waker::current().wake();
      }
      events.push(match event {
                    Event::Data(stream, data) => json!({"id": id, "event": "data", "stream": stream, "data": crate::jsc::payload::write(data)}),
                    Event::Error(stream, error) => json!({"id": id, "event": "error", "stream": stream, "error": error_value(&error)}),
                    Event::Written(stream, count) => json!({"id": id, "event": "written", "stream": stream, "count": count}),
                    Event::Finish(stream) => {
                        self.open_streams -= 1;
                        json!({"id": id, "event": "finish", "stream": stream})
                    }
                    Event::End(stream) => {
                        self.open_streams -= 1;
                        json!({"id": id, "event": "end", "stream": stream})
                    }
                    Event::Exit => continue,
                });
    }
    if self.exited.load(Ordering::Acquire)
      && self.status.is_none()
      && let Some(child) = &mut self.child
      && let Some(status) = child.try_wait()?
    {
      self.exit(status);
      events.push(json!({"id": id, "event": "exit", "code": self.code(), "signal": self.signal}));
    }
    for stream in self.finished.drain(..) {
      events.push(json!({"id": id, "event": "finish", "stream": stream}));
    }
    if (self.status.is_some() || self.child.is_none()) && self.open_streams == 0 {
      events.push(json!({"id": id, "event": "close", "code": self.code(), "signal": self.signal}));
      return Ok(true);
    }
    Ok(false)
  }

  // Collects the output until the process ends. On a timeout or too much output, it stops the process.
  fn wait(&mut self, deadline: Option<Instant>, limit: usize, kill_signal: &str) -> Result<Output> {
    let (mut stdout, mut stderr) = (Vec::<u8>::new(), Vec::<u8>::new());
    let error = loop {
      if self.status.is_none() && self.exited.load(Ordering::Acquire) {
        self.reap()?;
      }
      if self.status.is_some() && self.open_streams == 0 {
        break None;
      }
      self.drained.notify.notify_waiters();
      let event = match deadline {
        Some(deadline) => self
          .events
          .recv_timeout(deadline.saturating_duration_since(Instant::now())),
        None => self
          .events
          .recv()
          .map_err(|_| RecvTimeoutError::Disconnected),
      };
      match event {
        Ok(Event::Data(stream, data)) => {
          let output = match stream {
            "stdout" => &mut stdout,
            "stderr" => &mut stderr,
            _ => continue,
          };
          output.extend(data);
          if output.len() > limit {
            break Some(("ENOBUFS", libc::ENOBUFS));
          }
        }
        Ok(Event::End(_) | Event::Finish(_)) => self.open_streams -= 1,
        Ok(Event::Exit) | Err(RecvTimeoutError::Disconnected) if self.status.is_none() => {
          self.reap()?;
        }
        Err(RecvTimeoutError::Disconnected) => break None,
        Err(RecvTimeoutError::Timeout) => {
          break Some(("ETIMEDOUT", libc::ETIMEDOUT));
        }
        Ok(_) => {}
      }
    };
    if error.is_some() && self.status.is_none() {
      let _ = self.kill(kill_signal);
      self.reap()?;
    }
    Ok((stdout, stderr, error))
  }
}

#[derive(Default)]
pub(crate) struct State {
  children: HashMap<u64, Process>,
  next_id: u64,
}

impl State {
  fn add(&mut self, process: Process) -> u64 {
    self.next_id += 1;
    self.children.insert(self.next_id, process);
    self.next_id
  }

  fn child(&mut self, id: &Value) -> Result<&mut Process> {
    self
      .children
      .get_mut(&id.as_u64().context("Expected child ID")?)
      .context("Child process is closed")
  }

  pub(crate) fn call(&mut self, op: &str, args: &Value) -> Result<Value> {
    match op {
      "sync" => {
        let mut state = State::default();
        let config = &args[2];
        let spawned = state.call("spawn", args)?;
        if !spawned["error"].is_null() {
          return Ok(spawned);
        }
        let id = &spawned["id"];
        if config["stdio"][0] == "pipe" {
          if !config["input"].is_null() {
            state.call("write", &json!([id, config["input"]]))?;
          }
          state.call("end", &json!([id]))?;
        }
        let deadline = config["timeout"]
          .as_u64()
          .filter(|v| *v > 0)
          .map(|v| Instant::now() + Duration::from_millis(v));
        let limit = config["maxBuffer"].as_u64().unwrap_or(1024 * 1024) as usize;
        let signal = config["killSignal"]
          .as_str()
          .or_else(|| {
            let number = config["killSignal"].as_i64()?;
            crate::node::SIGNALS
              .iter()
              .find(|(_, signal)| i64::from(*signal) == number)
              .map(|(name, _)| *name)
          })
          .unwrap_or("SIGTERM");
        let process = state.child(id)?;
        let (stdout, stderr, error) = process.wait(deadline, limit, signal)?;
        let output = |data: Vec<u8>, index: usize| {
          if config["stdio"][index] == "pipe" {
            crate::jsc::payload::write(data)
          } else {
            Value::Null
          }
        };
        let mut result = json!({"pid":spawned["pid"],"stdout":output(stdout, 1),"stderr":output(stderr, 2),"status":process.code(),"signal":process.signal});
        if let Some((code, errno)) = error {
          result["error"] = json!({"code":code,"errno":cfg!(unix).then_some(-errno)});
        }
        Ok(result)
      }
      "unref" => {
        // A child that failed to spawn has no ID.
        if let Some(process) = args[0].as_u64().and_then(|id| self.children.get_mut(&id)) {
          process.unreferenced = args[1] == true;
        }
        Ok(Value::Null)
      }
      "spawn" => Ok(match Process::spawn(args)? {
        Ok((process, pid)) => json!({"id": self.add(process), "pid": pid}),
        Err(error) => json!({"error": error_value(&error)}),
      }),
      "pause" | "destroy" => {
        if let Some(process) = args[0].as_u64().and_then(|id| self.children.get(&id)) {
          let next = if op == "destroy" {
            CLOSED
          } else {
            u8::from(args[2] == true)
          };
          process.gate(&args[1], next);
        }
        Ok(Value::Null)
      }
      "poll" => {
        let mut events = Vec::new();
        let mut closed = Vec::new();
        for (&id, process) in &mut self.children {
          if process.poll(id, &mut events)? {
            closed.push(id);
          }
        }
        for id in closed {
          self.children.remove(&id);
        }
        Ok(json!(events))
      }
      "write" | "end" => {
        let process = self.child(&args[0])?;
        let name = if op == "end" { &args[1] } else { &args[2] };
        let bytes = (op == "write").then_some(&args[1]);
        process.send(name.as_str().unwrap_or("stdin"), bytes)?;
        Ok(Value::Null)
      }
      "kill" => {
        let Some(process) = self
          .children
          .get_mut(&args[0].as_u64().context("Expected child ID")?)
        else {
          return Ok(json!(false));
        };
        let signal = args[1].as_str().context("Expected signal")?;
        Ok(json!(process.kill(signal)?))
      }
      "input" => {
        // On Unix a `File`, since the methods of `io::stdin()` add code. Windows keeps `io::stdin()`, which reads a
        // console as UTF-8 and a missing handle as empty.
        #[cfg(unix)]
        let Ok(stdin) = std::os::fd::AsFd::as_fd(&io::stdin()).try_clone_to_owned() else {
          return Ok(Value::Null);
        };
        #[cfg(unix)]
        let stdin: Box<dyn Read + Send> = Box::new(std::fs::File::from(stdin));
        #[cfg(windows)]
        let stdin: Box<dyn Read + Send> = Box::new(io::stdin());
        let (sender, receiver) = mpsc::sync_channel(8);
        let mut process = Process::new(None, receiver, false);
        process.read_thread("fd0", stdin, &sender, &Waker::current())?;
        Ok(json!(self.add(process)))
      }
      "channel" => {
        #[cfg(unix)]
        {
          let fd = i32::try_from(args[0].as_i64().context("Expected a descriptor")?)?;
          Ok(Process::channel(fd)?.map_or(Value::Null, |process| json!(self.add(process))))
        }
        #[cfg(not(unix))]
        Ok(Value::Null)
      }
      #[cfg(unix)]
      "flush" => {
        if let Some(process) = args[0].as_u64().and_then(|id| self.children.get_mut(&id)) {
          process.flush(&args[1])?;
        }
        Ok(Value::Null)
      }
      _ => bail!("Unsupported child process operation: {op}"),
    }
  }
}

#[cfg(all(test, unix))]
mod tests {
  use super::{Event, Resume};
  use serde_json::json;
  use std::time::Duration;

  #[test]
  fn output_pipes_read_on_the_network_thread_and_pause_alone() {
    let mut state = super::State::default();
    let script = "printf e >&2; head -c 1048576 /dev/zero";
    let spawned = state
      .call("spawn", &json!(["/bin/sh", ["-c", script], {}]))
      .unwrap();
    let id = spawned["id"].clone();
    state.call("pause", &json!([id, "stdout", true])).unwrap();
    let process = state.child(&id).unwrap();
    assert!((process.readers.iter()).all(|(_, _, reader)| matches!(reader, Resume::Task(_))));
    let (mut stdout, mut ended) = (0, Vec::new());
    let next = |process: &mut super::Process| {
      process.drained.notify.notify_waiters();
      process.events.recv_timeout(Duration::from_secs(5)).ok()
    };
    loop {
      match next(process).expect("stderr reads while stdout is paused") {
        Event::Data("stdout", data) => stdout += data.len(),
        Event::Data("stderr", _) => break,
        _ => {}
      }
    }
    assert!(stdout < 1048576);
    state.call("pause", &json!([id, "stdout", false])).unwrap();
    let process = state.child(&id).unwrap();
    while ended.len() < 2 {
      match next(process).expect("stdout ends after resume") {
        Event::Data("stdout", data) => stdout += data.len(),
        Event::End(name) => ended.push(name),
        _ => {}
      }
    }
    assert_eq!(stdout, 1048576);
  }
}
