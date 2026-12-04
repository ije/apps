// CVDisplayLink, not CADisplayLink: the build targets macOS 10.15, and the NSScreen and NSView display links
// need macOS 14 and fire on the main run loop, which a busy main script would block.

// CVDisplayLink is deprecated since macOS 15, for the display links above.
#![allow(deprecated)]

use crate::platform::{Callbacks, events, lock, post};
use block2::RcBlock;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVDisplayLink, CVTimeStamp, kCVReturnSuccess};
use std::{
  cell::Cell,
  ptr::NonNull,
  sync::{Arc, Mutex, atomic},
  time::{Duration, Instant},
};

// One per display that ever had a window, never freed: CVDisplayLinkStop can return while the output
// handler still runs, and that handler reads the screen.
struct Screen {
  id: u32,
  // Start and stop under this lock only. The handler never takes it, because a stop can wait for the handler.
  link: Mutex<Option<Link>>,
  windows: Mutex<Vec<Arc<Pulse>>>,
}

// A display without a display link, like some virtual ones, ticks from a thread at 60 Hz.
struct Link {
  display: Option<CFRetained<CVDisplayLink>>,
  running: bool,
}

// SAFETY: CoreVideo display links can be driven from any thread.
unsafe impl Send for Link {}

static SCREENS: Mutex<Vec<&'static Screen>> = Mutex::new(Vec::new());

impl Screen {
  fn of(id: u32) -> &'static Self {
    let mut screens = lock(&SCREENS);
    match screens.iter().find(|screen| screen.id == id) {
      Some(screen) => screen,
      None => {
        let screen: &'static Screen = Box::leak(Box::new(Screen {
          id,
          link: Mutex::default(),
          windows: Mutex::default(),
        }));
        screens.push(screen);
        screen
      }
    }
  }

  fn make_link(&'static self) -> Result<Link, String> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: `raw` is a valid out pointer, and a created link comes with one reference for us.
    let display = unsafe {
      let made = CVDisplayLink::create_with_cg_display(self.id, NonNull::from(&mut raw));
      NonNull::new(raw)
        .filter(|_| made == kCVReturnSuccess)
        .map(|raw| CFRetained::from_raw(raw))
    };
    let display = display.ok_or_else(|| format!("no display link for display {}", self.id))?;
    let last = Cell::new(None::<Instant>);
    let handler = RcBlock::new(move |_, _, out: NonNull<CVTimeStamp>, _, _| {
      // Ticks come up to 1 ms early or late. Frame times follow them in even steps of one refresh.
      // SAFETY: CoreVideo passes a live timestamp.
      let out = unsafe { out.as_ref() };
      let period = out.videoRefreshPeriod as f64 / f64::from(out.videoTimeScale);
      let period = Duration::try_from_secs_f64(period).unwrap_or_default();
      let now = Instant::now();
      let at = match last.get().map(|last| last + period) {
        Some(even) if now.max(even) - now.min(even) < period / 2 => {
          even + now.saturating_duration_since(even) / 8 - even.saturating_duration_since(now) / 8
        }
        _ => now,
      };
      last.set(Some(at));
      lock(&self.windows).iter().for_each(|pulse| pulse.beat(at));
      kCVReturnSuccess
    });
    // SAFETY: CoreVideo copies the block, which only reads a screen that lives for good.
    match unsafe { display.set_output_handler(RcBlock::as_ptr(&handler)) } {
      code if code == kCVReturnSuccess => Ok(Link {
        display: Some(display),
        running: false,
      }),
      code => Err(format!(
        "the display link of display {} takes no handler: error {code}",
        self.id
      )),
    }
  }

  fn join(&'static self, pulse: &Arc<Pulse>) {
    let mut link = lock(&self.link);
    let link = link.get_or_insert_with(|| {
      self.make_link().unwrap_or_else(|error| {
        eprintln!("apps: {error}, so its windows draw at 60 Hz");
        Link {
          display: None,
          running: false,
        }
      })
    });
    lock(&self.windows).push(pulse.clone());
    if link.running {
      return;
    }
    let started = link.display.as_ref().map(|display| display.start());
    if let Some(code) = started.filter(|code| *code != kCVReturnSuccess) {
      eprintln!(
        "apps: the display link of display {} did not start: error {code}, so its windows draw at 60 Hz",
        self.id
      );
      link.display = None;
    }
    if link.display.is_none() {
      std::thread::spawn(move || self.tick());
    }
    link.running = true;
  }

  // Ticks until no window is left.
  fn tick(&self) {
    const PERIOD: Duration = Duration::from_nanos(16_666_667);
    let mut next = Instant::now();
    loop {
      // A late tick doesn't make the next ones come faster.
      next = (next + PERIOD).max(Instant::now());
      std::thread::sleep(next.saturating_duration_since(Instant::now()));
      let mut link = lock(&self.link);
      let windows = lock(&self.windows);
      if windows.is_empty() {
        if let Some(link) = link.as_mut() {
          link.running = false;
        }
        return;
      }
      drop(link);
      let at = Instant::now();
      windows.iter().for_each(|pulse| pulse.beat(at));
    }
  }

  fn part(&self, pulse: &Arc<Pulse>) {
    let mut link = lock(&self.link);
    let mut windows = lock(&self.windows);
    windows.retain(|other| !Arc::ptr_eq(other, pulse));
    let idle = windows.is_empty();
    drop(windows);
    if let Some(link) = link.as_mut().filter(|link| idle && link.running) {
      // A last handler call can still come. It finds no windows. A ticking thread ends itself.
      if let Some(display) = &link.display {
        display.stop();
        link.running = false;
      }
    }
  }
}

// At most one frame call waits at a time.
struct Pulse {
  callbacks: Callbacks,
  waiting: atomic::AtomicBool,
}

impl Pulse {
  fn beat(self: &Arc<Self>, at: Instant) {
    if self.waiting.swap(true, atomic::Ordering::AcqRel) {
      return;
    }
    let pulse = self.clone();
    post(
      self.callbacks.thread,
      Box::new(move || {
        pulse.waiting.store(false, atomic::Ordering::Release);
        events().tick(pulse.callbacks, Some(at));
      }),
    );
  }
}

pub(crate) struct Pacer {
  pulse: Arc<Pulse>,
  on: Option<&'static Screen>,
  wants: bool,
  visible: bool,
  display: Option<u32>,
  closed: bool,
}

impl Pacer {
  pub fn new(callbacks: Callbacks) -> Arc<Mutex<Self>> {
    Arc::new(Mutex::new(Self {
      pulse: Arc::new(Pulse {
        callbacks,
        waiting: atomic::AtomicBool::new(false),
      }),
      on: None,
      wants: false,
      visible: false,
      display: None,
      closed: false,
    }))
  }

  // Whether the window wants display ticks.
  pub fn want(&mut self, on: bool) {
    self.wants = on;
    self.sync();
  }

  // Where the window is: shown on a screen, and the display that it is on.
  pub fn place(&mut self, visible: bool, display: Option<u32>) {
    (self.visible, self.display) = (visible, display);
    self.sync();
  }

  pub fn display(&self) -> Option<u32> {
    self.display
  }

  pub fn close(&mut self) {
    self.closed = true;
    self.sync();
  }

  fn sync(&mut self) {
    let target = self
      .display
      .filter(|_| self.wants && self.visible && !self.closed);
    if self.on.map(|screen| screen.id) == target {
      return;
    }
    if let Some(screen) = self.on.take() {
      screen.part(&self.pulse);
    }
    let Some(id) = target else {
      return;
    };
    let screen = Screen::of(id);
    screen.join(&self.pulse);
    self.on = Some(screen);
  }
}

impl Drop for Pacer {
  fn drop(&mut self) {
    if let Some(screen) = self.on.take() {
      screen.part(&self.pulse);
    }
  }
}
