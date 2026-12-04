use super::*;
use ::wry::{WebViewBuilderExtUnix, WebViewExtUnix};
use gtk::{gdk, gio, glib, prelude::*};
use std::cell::Cell;
use webkit2gtk::{
  LoadEvent, SettingsExt, SnapshotOptions, SnapshotRegion, WebViewExt, WebsiteDataManagerExtManual,
  WebsiteDataTypes,
};

pub(crate) struct Window {
  window: gtk::Window,
  attached: Cell<bool>,
  // Device pixels per CSS pixel of the parent window.
  scale: Cell<f64>,
  visible: bool,
  shown: Cell<bool>,
  bounds: Cell<Option<[f64; 4]>>,
  closed: Rc<Cell<bool>>,
}

impl Window {
  pub fn new(
    parent: Option<RawWindowHandle>,
    scale: f64,
    options: &Value,
    events: Arc<Events>,
  ) -> Result<Self> {
    if let Some(parent) = parent {
      ensure!(
        matches!(parent, RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)),
        "WebKitGTK embedding requires X11 or XWayland; on Wayland, install XWayland or start the app with WAYLAND_DISPLAY unset"
      );
    }
    if !gtk::is_initialized() {
      gdk::set_allowed_backends("x11");
    }
    gtk::init().context("WebKitGTK requires an X11 display and GTK on the main thread")?;
    ensure!(
      gdk::Display::default().is_some_and(|display| display.is::<gdkx11::X11Display>()),
      "WebKitGTK embedding requires the GDK X11 backend"
    );
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title(options["title"].as_str().unwrap_or("Browser"));
    window.set_default_size(900, 650);
    window.realize();
    let closed = Rc::new(Cell::new(false));
    let close = closed.clone();
    window.connect_delete_event(move |window, _| {
      close.set(true);
      window.hide();
      events.push(json!({"type":"closed"}));
      glib::Propagation::Stop
    });
    let result = Self {
      window,
      attached: Cell::new(false),
      scale: Cell::new(1.),
      visible: options["show"] != false,
      shown: Cell::new(true),
      bounds: Cell::new(None),
      closed,
    };
    if let Some(parent) = parent {
      result.attach(parent, scale)?;
    } else if options["show"] != false {
      result.window.show();
    }
    Ok(result)
  }

  pub fn build(&self, builder: WebViewBuilder<'_>, events: Arc<Events>) -> Result<WebView> {
    let view = builder.build_gtk(&self.window)?;
    let webkit = view.webview();
    let failed = Rc::new(Cell::new(false));
    let failure = failed.clone();
    let failures = events.clone();
    webkit.connect_load_failed(move |_, _, url, error| {
      failure.set(true);
      failures.push(json!({"type":"did-fail-load", "url":url, "error":error.to_string()}));
      true
    });
    let loads = events.clone();
    let count = Rc::new(Cell::new(0u64));
    webkit.connect_load_changed(move |view, event| {
            match event {
                LoadEvent::Started => {
                    failed.set(false);
                    count.set(count.get() + 1);
                    loads.push(json!({"type":"did-start-loading", "url":view.uri().unwrap_or_default().as_str()}));
                }
                LoadEvent::Finished if !failed.get() => {
                    // WebKitGTK 2.52 can send the title after the end of the load.
                    // The answer of a script comes after it.
                    let (loads, count, load) = (loads.clone(), count.clone(), count.get());
                    let page = view.clone();
                    view.run_javascript_in_world("0", "apps", None::<&gio::Cancellable>, move |_| {
                        if count.get() == load {
                            loads.push(json!({"type":"did-finish-load", "url":page.uri().unwrap_or_default().as_str(), "title":page.title().unwrap_or_default().as_str(), "canGoBack":page.can_go_back(), "canGoForward":page.can_go_forward()}));
                        }
                    });
                }
                _ => {}
            }
        });
    let titles = events.clone();
    webkit.connect_title_notify(move |view| {
      titles.push(
        json!({"type":"page-title-updated", "title":view.title().unwrap_or_default().as_str()}),
      )
    });
    webkit.connect_web_process_terminated(move |_, _| {
      events.push(json!({"type":"render-process-gone"}))
    });
    webkit.show();
    Ok(view)
  }

  pub fn attach(&self, parent: RawWindowHandle, scale: f64) -> Result<()> {
    let xid = match parent {
      RawWindowHandle::Xlib(parent) => parent.window,
      RawWindowHandle::Xcb(parent) => parent.window.get() as _,
      _ => bail!(
        "WebKitGTK embedding requires X11 or XWayland; on Wayland, install XWayland or start the app with WAYLAND_DISPLAY unset"
      ),
    };
    let display = self
      .window
      .display()
      .downcast::<gdkx11::X11Display>()
      .map_err(|_| anyhow::anyhow!("Expected an X11 display"))?;
    let parent = gdkx11::X11Window::foreign_new_for_display(&display, xid);
    let native = self
      .window
      .window()
      .context("Browser window is unavailable")?;
    self.window.hide();
    self.window.set_decorated(false);
    native.set_override_redirect(true);
    native.reparent(parent.upcast_ref(), 0, 0);
    native.raise();
    self.attached.set(true);
    self.scale.set(scale);
    let bounds = self.bounds.take().unwrap_or([0., 0., 800., 600.]);
    self.set_bounds(bounds)
  }

  pub fn detach(&self) -> Result<()> {
    self.window.hide();
    let native = self
      .window
      .window()
      .context("Browser window is unavailable")?;
    native.reparent(
      &native
        .screen()
        .root_window()
        .context("Browser root window is unavailable")?,
      0,
      0,
    );
    self.attached.set(false);
    Ok(())
  }

  pub fn set_visible(&self, visible: bool) -> Result<()> {
    self.shown.set(visible);
    let bounds = self.bounds.take().unwrap_or([0., 0., 800., 600.]);
    self.set_bounds(bounds)
  }

  pub fn set_bounds(&self, bounds: [f64; 4]) -> Result<()> {
    if self.bounds.get() == Some(bounds) {
      return Ok(());
    }
    let [x, y, width, height] = bounds;
    self.window.set_visible(
      (self.attached.get() || self.visible)
        && self.shown.get()
        && !self.closed.get()
        && width > 0.
        && height > 0.,
    );
    // Bounds are CSS pixels. GDK places windows in its own units, device pixels over its scale.
    let unit = self.scale.get() / f64::from(self.window.scale_factor().max(1));
    let [x, y] = [x, y].map(|value| (value * unit).round() as i32);
    let [width, height] = [width, height].map(|value| ((value * unit).round() as i32).max(1));
    self.window.resize(width, height);
    if self.attached.get() {
      self
        .window
        .window()
        .context("Browser window is unavailable")?
        .move_resize(x, y, width, height);
    }
    self.bounds.set(Some(bounds));
    Ok(())
  }

  pub fn command(
    &self,
    view: &WebView,
    operation: &str,
    arguments: &Value,
    events: &Arc<Events>,
  ) -> Result<()> {
    let webkit = view.webview();
    match operation {
      "loadHTML" => webkit.load_html(
        arguments["html"].as_str().unwrap(),
        arguments["baseURL"].as_str(),
      ),
      "inspect" => {
        WebViewExt::settings(&webkit)
          .context("Browser settings are unavailable")?
          .set_enable_developer_extras(true);
        view.open_devtools();
      }
      "back" => webkit.go_back(),
      "forward" => webkit.go_forward(),
      "reload" => webkit.reload(),
      "stop" => webkit.stop_loading(),
      "clearStorage" => {
        let manager = webkit
          .website_data_manager()
          .context("Browser data store is unavailable")?;
        let events = events.clone();
        let id = arguments["id"].clone();
        manager.clear(
          WebsiteDataTypes::ALL,
          glib::TimeSpan::from_seconds(0),
          None::<&gio::Cancellable>,
          move |result| events.complete(&id, result.map(|_| Value::Null).map_err(Into::into)),
        );
      }
      "capture" => {
        let events = events.clone();
        let arguments = arguments.clone();
        let scale = webkit.scale_factor() as f64;
        webkit.snapshot(
          SnapshotRegion::Visible,
          SnapshotOptions::NONE,
          None::<&gio::Cancellable>,
          move |result| {
            let png = (|| -> Result<Vec<u8>> {
              let surface = gtk::cairo::ImageSurface::try_from(result?)
                .map_err(|_| anyhow::anyhow!("Browser snapshot is not an image"))?;
              let pixels =
                gdk::pixbuf_get_from_surface(&surface, 0, 0, surface.width(), surface.height())
                  .context("Browser snapshot is empty")?;
              Ok(pixels.save_to_bufferv("png", &[])?)
            })();
            events.capture(&arguments, png, scale);
          },
        );
      }
      _ => bail!("Unknown browser operation: {operation}"),
    }
    Ok(())
  }
}

impl Drop for Window {
  fn drop(&mut self) {
    unsafe {
      self.window.destroy();
    }
  }
}

#[cfg(test)]
impl raw_window_handle::HasWindowHandle for Window {
  fn window_handle(
    &self,
  ) -> std::result::Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
    let native = self
      .window
      .window()
      .ok_or(raw_window_handle::HandleError::Unavailable)?
      .downcast::<gdkx11::X11Window>()
      .map_err(|_| raw_window_handle::HandleError::Unavailable)?;
    let handle = raw_window_handle::XlibWindowHandle::new(native.xid());
    Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(RawWindowHandle::Xlib(handle)) })
  }
}

// GTK runs only while the runtime polls its views. After each turn, a thread waits on the descriptors and the timeout
// of GLib's main context, and wakes the runtime when GTK has work, so an idle view costs no CPU.
pub(crate) fn pump() {
  use glib::ffi;
  unsafe {
    let context = ffi::g_main_context_default();
    if ffi::g_main_context_acquire(context) == 0 {
      return crate::wake();
    }
    let mut fds: Vec<ffi::GPollFD> = Vec::new();
    let mut idle = false;
    for _ in 0..64 {
      let mut priority = 0;
      ffi::g_main_context_prepare(context, &mut priority);
      let mut timeout = 0;
      loop {
        let count = ffi::g_main_context_query(
          context,
          priority,
          &mut timeout,
          fds.as_mut_ptr(),
          fds.capacity() as i32,
        ) as usize;
        if count <= fds.capacity() {
          fds.set_len(count);
          break;
        }
        fds.reserve(count);
      }
      ffi::g_poll(fds.as_mut_ptr(), fds.len() as u32, 0);
      if ffi::g_main_context_check(context, priority, fds.as_mut_ptr(), fds.len() as i32) != 0 {
        ffi::g_main_context_dispatch(context);
        continue;
      }
      idle = timeout != 0;
      for fd in &mut fds {
        fd.revents = 0;
      }
      if idle {
        watch(fds, timeout);
      }
      break;
    }
    ffi::g_main_context_release(context);
    if !idle {
      crate::wake();
    }
  }
}

struct Watch {
  fds: Vec<glib::ffi::GPollFD>,
  timeout: i32,
  turn: u64,
}

struct Watcher {
  watch: Mutex<Watch>,
  changed: std::sync::Condvar,
  cancel: std::os::unix::net::UnixStream,
}

fn watch(fds: Vec<glib::ffi::GPollFD>, timeout: i32) {
  use std::io::Write as _;
  static WATCHER: std::sync::OnceLock<Watcher> = std::sync::OnceLock::new();
  let watcher = WATCHER.get_or_init(|| {
    let (cancel, cancelled) =
      std::os::unix::net::UnixStream::pair().expect("cannot make the GLib watch socket");
    cancelled
      .set_nonblocking(true)
      .expect("cannot make the GLib watch socket");
    std::thread::Builder::new()
      .name("apps-glib-watch".into())
      .spawn(move || run(WATCHER.wait(), cancelled))
      .expect("cannot start the GLib watch thread");
    Watcher {
      watch: Mutex::new(Watch {
        fds: Vec::new(),
        timeout: -1,
        turn: 0,
      }),
      changed: std::sync::Condvar::new(),
      cancel,
    }
  });
  let mut current = watcher.watch.lock().unwrap();
  *current = Watch {
    fds,
    timeout,
    turn: current.turn + 1,
  };
  drop(current);
  watcher.changed.notify_one();
  let _ = (&watcher.cancel).write(&[0]);
}

fn run(watcher: &Watcher, cancelled: std::os::unix::net::UnixStream) {
  use std::io::Read as _;
  use std::os::fd::AsRawFd as _;
  let mut seen = 0;
  loop {
    let mut current = watcher.watch.lock().unwrap();
    while current.turn == seen {
      current = watcher.changed.wait(current).unwrap();
    }
    seen = current.turn;
    let mut fds = current.fds.clone();
    let timeout = current.timeout;
    drop(current);
    while (&cancelled).read(&mut [0; 64]).is_ok_and(|count| count > 0) {}
    fds.push(glib::ffi::GPollFD {
      fd: cancelled.as_raw_fd(),
      events: glib::ffi::G_IO_IN as u16,
      revents: 0,
    });
    unsafe { glib::ffi::g_poll(fds.as_mut_ptr(), fds.len() as u32, timeout) };
    // A newer turn replaces this one, and GTK has no work for the old descriptors.
    if watcher.watch.lock().unwrap().turn == seen {
      crate::wake();
    }
  }
}
