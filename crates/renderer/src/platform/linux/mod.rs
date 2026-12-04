mod gpu;
mod input;
mod video;
mod wayland;
mod x11;

use super::post;
use super::threads::{self, Task};
use crate::{Cursor, Event, Pixels, Point, Rect, Scene, Size, WindowChange, WindowOptions};
use crate::{
  WindowState,
  platform::{Callbacks, events, lock, merge},
};
use anyhow::Result;
pub(crate) use gpu::Atlas;
use gpu::{Capture, Drawn, Renderer};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use rustc_hash::FxHashMap;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::{cell::Cell, cell::RefCell, collections::BTreeMap, collections::VecDeque};
use std::{rc::Rc, time::Duration, time::Instant};
pub(crate) use video::SURFACES;

type Job = Box<dyn FnOnce()>;
type Watcher = Box<dyn FnMut() -> bool>;

static INBOX: Mutex<Option<Vec<Task>>> = Mutex::new(Some(vec![]));
static BELL: OnceLock<OwnedFd> = OnceLock::new();

#[derive(Default)]
struct Turn {
  main: Cell<bool>,
  done: Cell<bool>,
  soon: RefCell<VecDeque<Job>>,
  due: RefCell<BTreeMap<(Instant, u64), Job>>,
  count: Cell<u64>,
  // The call is `None` while it runs.
  watches: RefCell<Vec<(RawFd, i16, Option<Watcher>)>>,
  windows: RefCell<FxHashMap<u64, Rc<dyn Native>>>,
  // The last pointer move or wheel, held until other input or the end of the turn, so a burst dispatches once.
  motion: RefCell<Option<(Callbacks, Event)>>,
}

thread_local! {
    static ON_DISPLAY: Cell<bool> = const { Cell::new(false) };
    static TURN: Turn = Turn::default();
    static DISPLAY: Cell<Option<Rc<dyn Display>>> = const { Cell::new(None) };
}

pub mod clipboard {
  use super::{display_call, with_display};

  // The display thread only starts a read. The caller waits for the owner of the clipboard.
  pub fn text() -> Option<String> {
    display_call(|| with_display(|display| display.read_clipboard()))?()
  }
  pub fn types() -> Vec<String> {
    display_call(|| with_display(|display| display.clipboard_types()))
      .map_or_else(Vec::new, |read| read())
  }
  pub fn read(kind: &str) -> Option<Vec<u8>> {
    let kind = kind.to_owned();
    display_call(move || with_display(|display| display.read_clipboard_data(&kind)))?()
  }
  pub fn write(items: Vec<(String, Vec<u8>)>) {
    display_call(move || with_display(|display| display.write_clipboard(items)));
  }
}

fn with_display<R>(read: impl FnOnce(&Rc<dyn Display>) -> R) -> R {
  let display = DISPLAY.take().expect("the display thread has a connection");
  DISPLAY.set(Some(display.clone()));
  read(&display)
}

pub(super) fn on_display() -> bool {
  ON_DISPLAY.with(Cell::get)
}

pub(crate) fn on_main() -> bool {
  TURN.with(|turn| turn.main.get())
}

/// Runs `f` in the next turn of the loop, outside the event being handled.
pub(super) fn soon(f: impl FnOnce() + 'static) {
  TURN.with(|turn| turn.soon.borrow_mut().push_back(Box::new(f)));
}

/// Sends input to the window. Pointer moves and wheel steps merge until other input comes or the turn ends.
pub(super) fn send(calls: Callbacks, event: Event) {
  TURN.with(|turn| {
    let mut held = turn.motion.take();
    if !matches!(event, Event::PointerMove { .. } | Event::Wheel { .. }) {
      if let Some((kept, last)) = held {
        deliver(kept, last);
      }
      deliver(calls, event);
      return;
    }
    let merged = held
      .as_mut()
      .is_some_and(|(kept, last)| kept.id == calls.id && merge(last, &event));
    if !merged && let Some((kept, last)) = held.replace((calls, event)) {
      deliver(kept, last);
    }
    turn.motion.replace(held);
  })
}

fn deliver(calls: Callbacks, event: Event) {
  to_page(calls, move || {
    events().input(calls, event);
  });
}

// Input that waits on main to go to a page.
static ON_MAIN: AtomicUsize = AtomicUsize::new(0);

// Input goes straight to the page, so a busy main script doesn't hold it back. While keys wait on main for its
// key filter, other input follows them there, so the page gets all input in order.
pub(super) fn to_page(calls: Callbacks, job: impl FnOnce() + Send + 'static) {
  let send = move || post(calls.thread, Box::new(job));
  match ON_MAIN.load(Ordering::Acquire) {
    0 => send(),
    _ => via_main(send),
  }
}

/// Runs input on main on its way to the page: keys, for the key filter, and the input that comes after them.
pub(super) fn via_main(job: impl FnOnce() + Send + 'static) {
  ON_MAIN.fetch_add(1, Ordering::AcqRel);
  native_post(Box::new(move || {
    job();
    ON_MAIN.fetch_sub(1, Ordering::AcqRel);
  }));
}

/// Sends the held pointer move or wheel.
pub(super) fn send_motion() {
  if let Some((calls, event)) = TURN.with(|turn| turn.motion.take()) {
    deliver(calls, event);
  }
}

pub(super) fn watch(fd: RawFd, write: bool, f: impl FnMut() -> bool + 'static) {
  let events = if write { libc::POLLOUT } else { libc::POLLIN };
  TURN.with(|turn| {
    turn
      .watches
      .borrow_mut()
      .push((fd, events, Some(Box::new(f))))
  });
}

fn display_after(delay: Duration, f: impl FnOnce() + 'static) {
  TURN.with(|turn| {
    let number = turn.count.replace(turn.count.get() + 1);
    let at = Instant::now() + delay;
    turn.due.borrow_mut().insert((at, number), Box::new(f));
  });
}

fn display_post(task: Task) {
  let mut inbox = lock(&INBOX);
  let Some(tasks) = inbox.as_mut() else {
    return;
  };
  let wake = tasks.is_empty();
  tasks.push(task);
  drop(inbox);
  if !wake {
    return;
  }
  if let Some(bell) = BELL.get() {
    let one = 1u64;
    // SAFETY: an eventfd takes 8 bytes. A full counter still wakes the loop, so the result doesn't matter.
    unsafe { libc::write(bell.as_raw_fd(), (&raw const one).cast(), 8) };
  }
}

pub(super) use threads::enqueue_main as native_post;
pub(crate) use threads::run_after as native_after;

fn display_call<R: Send + 'static>(job: impl FnOnce() -> R + Send + 'static) -> Option<R> {
  BELL.get()?;
  if ON_DISPLAY.with(Cell::get) {
    return Some(job());
  }
  let (sent, answer) = mpsc::sync_channel(1);
  display_post(Box::new(move || {
    let _ = sent.send(job());
  }));
  answer.recv().ok()
}

trait Display {
  fn fd(&self) -> RawFd;
  /// False when the connection broke.
  fn prepare(&self) -> bool;
  fn finish(&self, readable: bool) -> bool;
  fn read_clipboard(&self) -> Read<Option<String>>;
  /// The MIME types on the clipboard, with all text types as `text/plain`.
  fn clipboard_types(&self) -> Read<Vec<String>>;
  fn read_clipboard_data(&self, kind: &str) -> Read<Option<Vec<u8>>>;
  /// Each item is a MIME type and its data. `text/plain` is also offered under the other text types.
  fn write_clipboard(&self, items: Vec<(String, Vec<u8>)>);
  fn set_cursor(&self, cursor: Cursor);
  fn display_bounds(&self) -> Option<Rect>;
  fn open(self: Rc<Self>, options: &WindowOptions, calls: Callbacks) -> Result<Opened>;
}

type Opened = (Rc<dyn Native>, Handles);

/// A clipboard read that runs off the display thread, since the owner of the clipboard can take seconds to answer.
type Read<T> = Box<dyn FnOnce() -> T + Send>;

struct Handles(RawDisplayHandle, RawWindowHandle);
// SAFETY: the display thread keeps the connection and window alive until the render thread drops its renderer.
unsafe impl Send for Handles {}

enum Action {
  Title(String),
  Minimize,
  Zoom,
  Fullscreen,
  Raise,
  Resize(Size<Pixels>),
  Move,
  Parent(Option<u32>),
  CancelComposition,
}

enum Drawable {
  Ready([u32; 2]),
  Waiting,
  Hidden,
}

/// `scale` is device pixels per point, `extent` the content in points.
trait Native {
  fn scale(&self) -> f32;
  fn extent(&self) -> Size<Pixels>;
  fn state(&self) -> WindowState;
  fn active(&self) -> bool;
  fn want_frames(&self);
  fn place_ime(&self, _: Rect) {}
  fn limit_size(&self, max: i32);
  fn before_draw(&self) -> Drawable;
  fn after_draw(&self, drawn: Drawn);
  fn frame_done(&self, more: bool);

  fn act(&self, action: Action);
  fn handle(&self) -> RawWindowHandle;
}

/// Connects to X11 before Wayland, when both are available.
pub static PREFER_X11: AtomicBool = AtomicBool::new(false);

pub(crate) struct Platform;

impl Platform {
  pub fn new() -> Self {
    Self
  }

  pub fn run(&self, on_launch: Box<dyn FnOnce()>) {
    TURN.with(|turn| turn.main.set(true));
    let (ready, wait) = mpsc::sync_channel(0);
    std::thread::Builder::new()
      .name("apps-display".into())
      .spawn(move || {
        ON_DISPLAY.set(true);
        // SAFETY: eventfd takes only the counter and flags.
        let bell = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        assert!(bell >= 0, "cannot create the display eventfd");
        // SAFETY: the descriptor is new and has one owner.
        let _ = BELL.set(unsafe { OwnedFd::from_raw_fd(bell) });
        let named = |name| std::env::var(name).is_ok_and(|value| !value.is_empty());
        let x11 = named("DISPLAY");
        let wayland = named("WAYLAND_DISPLAY") || std::env::var_os("WAYLAND_SOCKET").is_some();
        // Wayland first, unless the app prefers X11. The other one when the first is missing or fails.
        let mut reasons = Vec::new();
        let mut attempt = |wanted: bool, connect: &dyn Fn() -> Result<Rc<dyn Display>>| {
          let connected = wanted.then(connect)?;
          connected
            .inspect_err(|error| reasons.push(format!("{error:#}")))
            .ok()
        };
        let mut connect = |use_x11: bool| {
          if use_x11 {
            attempt(x11, &|| Ok(x11::Client::connect()?))
          } else {
            attempt(wayland, &|| Ok(wayland::Client::connect(x11)?))
          }
        };
        let prefer_x11 = PREFER_X11.load(Ordering::Relaxed);
        let display = connect(prefer_x11).or_else(|| connect(!prefer_x11));
        let Some(display) = display else {
          eprintln!("apps: no display: {}", reasons.join("; "));
          std::process::exit(1);
        };
        DISPLAY.set(Some(display.clone()));
        let _ = ready.send(());
        let bell = BELL.get().map_or(-1, |bell| bell.as_raw_fd());
        let mut polled: Vec<libc::pollfd> = Vec::new();
        TURN.with(|turn| {
          loop {
            // Bound first: a temporary in a `for` header lives through the loop, and tasks post and queue more.
            let posted = std::mem::take(lock(&INBOX).as_mut().unwrap());
            for task in posted {
              task();
            }
            // Only what was queued before this turn runs, so a call that queues itself can't starve input.
            let queued = turn.soon.borrow().len();
            for _ in 0..queued {
              let Some(task) = turn.soon.borrow_mut().pop_front() else {
                break;
              };
              task();
            }
            send_motion();
            let now = Instant::now();
            loop {
              let task = match turn.due.borrow_mut().first_entry() {
                Some(first) if first.key().0 <= now => first.remove(),
                _ => break,
              };
              task();
            }
            if (turn.done.get() && turn.windows.borrow().is_empty()) || !display.prepare() {
              break;
            }
            let busy = turn.motion.borrow().is_some()
              || !turn.soon.borrow().is_empty()
              || lock(&INBOX).as_ref().is_some_and(|tasks| !tasks.is_empty());
            let next = turn
              .due
              .borrow()
              .first_key_value()
              .map(|(first, _)| first.0);
            let timeout = match next {
              _ if busy => 0,
              Some(when) => {
                let wait = when.saturating_duration_since(Instant::now());
                wait.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32
              }
              None => -1,
            };
            polled.clear();
            let listen = |fd, events| libc::pollfd {
              fd,
              events,
              revents: 0,
            };
            polled.push(listen(display.fd(), libc::POLLIN));
            polled.push(listen(bell, libc::POLLIN));
            polled.extend(
              turn
                .watches
                .borrow()
                .iter()
                .map(|(fd, events, _)| listen(*fd, *events)),
            );
            // SAFETY: the descriptors stay open while their watches exist, and the length is the list's.
            let count =
              unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, timeout) };
            let failure = (count < 0).then(std::io::Error::last_os_error);
            if let Some(failure) =
              failure.filter(|failure| failure.kind() != std::io::ErrorKind::Interrupted)
            {
              eprintln!("apps: poll: {failure}");
              break;
            }
            let ready = |at: usize| count > 0 && polled[at].revents != 0;
            if ready(1) {
              let mut rung = 0u64;
              // SAFETY: an eventfd gives 8 bytes.
              unsafe { libc::read(bell, (&raw mut rung).cast(), 8) };
            }
            if !display.finish(ready(0)) {
              break;
            }
            // Watches added during these calls have no entry in `polled`, and wait for the next turn.
            for at in (2..polled.len()).filter(|&at| ready(at)) {
              let fd = polled[at].fd;
              let mut watches = turn.watches.borrow_mut();
              let taken = watches
                .iter_mut()
                .find(|watch| watch.0 == fd)
                .and_then(|watch| watch.2.take());
              drop(watches);
              let Some(mut call) = taken else {
                continue;
              };
              let keep = call();
              let mut watches = turn.watches.borrow_mut();
              if let Some(index) = watches
                .iter()
                .position(|watch| watch.0 == fd && watch.2.is_none())
              {
                match keep {
                  true => watches[index].2 = Some(call),
                  false => drop(watches.swap_remove(index)),
                }
              }
            }
          }
        });
        let pending = lock(&INBOX).take();
        drop(pending);
        // GPU surfaces on other threads can still hold handles after a disconnect.
        if TURN.with(|turn| !turn.windows.borrow().is_empty()) {
          TURN.with(|turn| std::mem::forget(turn.windows.take()));
          std::mem::forget(display);
        }
        native_post(Box::new(threads::end_thread));
      })
      .expect("cannot start the display thread");
    wait.recv().expect("the display could not start");
    on_launch();
    threads::run_main_queue();
    crate::native::quit_handler();
  }

  pub fn quit() {
    native_post(Box::new(|| {
      if crate::native::should_quit() {
        display_post(Box::new(|| TURN.with(|turn| turn.done.set(true))));
        threads::end_thread();
      }
    }));
  }

  pub fn activate(_: bool) {}

  pub fn read_clipboard(&self) -> Option<String> {
    clipboard::text()
  }
  pub fn write_clipboard(&self, text: &str) {
    clipboard::write(vec![("text/plain".into(), text.as_bytes().to_vec())]);
  }
  pub fn set_cursor(&self, cursor: Cursor) {
    display_post(Box::new(move || {
      with_display(|display| display.set_cursor(cursor))
    }));
  }
  pub fn primary_display_bounds(&self) -> Option<Rect> {
    display_call(|| with_display(|display| display.display_bounds())).flatten()
  }

  pub fn open_window(&self, options: &WindowOptions, calls: Callbacks) -> Result<Window> {
    let options = options.clone();
    let transparent = options.transparent;
    let resizable = options.resizable;
    let control = WindowControl(calls.id.0);
    let (handles, size, scale) = display_call(move || -> Result<_> {
      let (native, handles) = with_display(|display| display.clone().open(&options, calls))?;
      let (size, scale) = (native.extent(), native.scale());
      TURN.with(|turn| turn.windows.borrow_mut().insert(calls.id.0, native));
      Ok((handles, size, scale))
    })
    .ok_or_else(|| anyhow::anyhow!("the display is closed"))??;
    let pixels = size.to_device(scale);
    let renderer = Renderer::new(
      handles.0,
      handles.1,
      [pixels.width as u32, pixels.height as u32],
      transparent,
      matches!(handles.1, RawWindowHandle::Wayland(_)),
    );
    let renderer = match renderer {
      Ok(renderer) => renderer,
      Err(error) => {
        control.close();
        return Err(error);
      }
    };
    if resizable {
      let max = renderer.max_side() as i32;
      control.post(move |native| native.limit_size(max));
    }
    Ok(Window {
      atlas: renderer.atlas().clone(),
      renderer: RefCell::new(Some(renderer)),
      control,
      calls,
      quiet: Cell::default(),
      initial: (size, scale),
    })
  }
}

pub(crate) struct Window {
  renderer: RefCell<Option<Renderer>>,
  initial: (Size<Pixels>, f32),
  atlas: Rc<Atlas>,
  control: WindowControl,
  calls: Callbacks,
  // `None` without a timer, else whether a frame came since the timer started.
  quiet: Cell<Option<bool>>,
}

// The control's calls work on the window too, as on macOS.
impl std::ops::Deref for Window {
  type Target = WindowControl;
  fn deref(&self) -> &WindowControl {
    &self.control
  }
}

impl Window {
  pub fn control(&self) -> &WindowControl {
    &self.control
  }

  pub fn atlas(&self) -> &Rc<Atlas> {
    &self.atlas
  }

  pub fn scale_factor(&self) -> f32 {
    self.initial.1
  }

  pub fn content_size(&self) -> Size<Pixels> {
    self.initial.0
  }

  pub fn state(&self) -> WindowState {
    self.control.state().unwrap_or_default()
  }

  pub fn request_frame(&self) {
    self.control.post(|native| native.want_frames());
  }

  // Draws once even while the window is hidden, like for a capture.
  pub fn force_frame(&self) {
    let calls = self.calls;
    post(
      calls.thread,
      Box::new(move || {
        events().frame(calls);
      }),
    );
  }

  // Draws `scene`, and returns the capture and the snapshot layers that it read. The window keeps its own size.
  pub fn draw(
    &self,
    scene: &Scene,
    _: Option<(Size<Pixels>, f32)>,
    capture: bool,
  ) -> (Capture, Vec<crate::Snapshot>) {
    if self.quiet.replace(Some(true)).is_none() {
      self.wait();
    }
    let mut snapshots = Vec::new();
    let drawable = self.control.query(|native| native.before_draw());
    let mut renderer = self.renderer.borrow_mut();
    let renderer = renderer
      .as_mut()
      .expect("the render thread owns the window");
    let Some(Drawable::Ready(pixels)) = drawable else {
      renderer.forget_frame();
      let hidden = !matches!(drawable, Some(Drawable::Waiting));
      return (
        (capture && hidden).then(|| Err(anyhow::anyhow!("the window is not on screen"))),
        snapshots,
      );
    };
    renderer.resize(pixels);
    let (drawn, image) = renderer.draw(scene, capture, &mut snapshots);
    self.control.post(move |native| native.after_draw(drawn));
    match drawn {
      Drawn::Again => events().appearance_changed(self.calls),
      Drawn::Retry(wait) => {
        let calls = self.calls;
        threads::run_after(wait, move || events().appearance_changed(calls));
      }
      _ => {}
    }
    (image, snapshots)
  }

  fn wait(&self) {
    let calls = self.calls;
    threads::run_after(crate::platform::QUIET, move || events().release(calls));
  }

  pub fn release(&self, scene: &Scene) {
    // Frames came since the timer started, so the quiet second starts again.
    if self.quiet.replace(Some(false)) == Some(true) {
      return self.wait();
    }
    self.quiet.set(None);
    // wgpu orders the writes to freed tiles after the frames that read them.
    self.atlas.release(scene.texels());
    if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
      renderer.release();
    }
  }
}

impl Drop for Window {
  fn drop(&mut self) {
    self.renderer.take();
    self.control.close();
  }
}

#[derive(Clone)]
pub struct WindowControl(u64);

macro_rules! pass_on {
    ($($name:ident => $action:ident,)*) => {$(
        pub fn $name(&self) {
            self.act(Action::$action);
        }
    )*};
}

impl WindowControl {
  fn close(&self) {
    let id = self.0;
    display_post(Box::new(move || {
      let native = TURN.with(|turn| turn.windows.borrow_mut().remove(&id));
      drop(native);
    }));
  }

  fn native(&self) -> Option<Rc<dyn Native>> {
    TURN.with(|turn| turn.windows.borrow().get(&self.0).cloned())
  }

  fn post(&self, job: impl FnOnce(&dyn Native) + Send + 'static) {
    let control = self.clone();
    display_post(Box::new(move || {
      if let Some(native) = control.native() {
        job(&*native);
      }
    }));
  }

  fn query<R: Send + 'static>(
    &self,
    job: impl FnOnce(&dyn Native) -> R + Send + 'static,
  ) -> Option<R> {
    let control = self.clone();
    display_call(move || control.native().map(|native| job(&*native))).flatten()
  }

  fn act(&self, action: Action) {
    self.post(move |native| native.act(action));
  }

  pub fn change(&self, change: WindowChange) {
    match change {
      WindowChange::Show(_) => self.act(Action::Raise),
      WindowChange::Parent(parent, _) => self.act(Action::Parent(match parent {
        Some(RawWindowHandle::Xcb(handle)) => Some(handle.window.get()),
        _ => None,
      })),
      WindowChange::CancelComposition => self.act(Action::CancelComposition),
      _ => {}
    }
  }

  pub fn set_title(&self, title: &str) {
    self.act(Action::Title(title.to_owned()));
  }

  pub fn set_button_visibility(&self, _: bool) {}

  pub fn set_button_position(&self, _: Option<Point<Pixels>>) {}

  pass_on! {
      minimize => Minimize,
      zoom => Zoom,
      titlebar_double_click => Zoom,
      toggle_fullscreen => Fullscreen,
      activate => Raise,
      start_window_move => Move,
  }

  pub fn resize(&self, extent: Size<Pixels>) {
    self.act(Action::Resize(extent));
  }

  pub fn is_active(&self) -> bool {
    self.query(|native| native.active()).unwrap_or(false)
  }

  pub fn state(&self) -> Option<WindowState> {
    self.query(|native| native.state())
  }

  pub fn scale_factor(&self) -> f32 {
    self.query(|native| native.scale()).unwrap_or(1.)
  }

  pub fn raw_window_handle(&self) -> Result<RawWindowHandle> {
    struct Handle(RawWindowHandle);
    // SAFETY: callers use the handle only for its documented lifetime.
    unsafe impl Send for Handle {}
    self
      .query(|native| Handle(native.handle()))
      .map(|handle| handle.0)
      .ok_or_else(|| anyhow::anyhow!("The window is closed"))
  }
}

fn app_name() -> String {
  let executable = std::env::current_exe().ok();
  let stem = executable.and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()));
  stem.unwrap_or_else(|| "apps".to_owned())
}
