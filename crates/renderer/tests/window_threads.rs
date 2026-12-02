use apps_renderer as renderer;
use renderer::{
  App, Child, Color, Event, Rect, Tree, View, Window, WindowOptions, node, point, px, size,
};
use std::{
  ops::Range,
  sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
  },
  time::{Duration, Instant},
};

#[derive(Default)]
struct Samples {
  frames: Vec<Instant>,
  presents: Vec<Instant>,
  captures: Vec<Instant>,
}

struct Page {
  animated: bool,
  running: Arc<AtomicBool>,
  samples: Arc<Mutex<Samples>>,
  count: u32,
  capture: Arc<AtomicBool>,
}

impl View for Page {
  fn selection(&mut self, _: &mut Window, _: &mut App) -> Option<renderer::Utf16Selection> {
    None
  }
  fn composition(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
    None
  }
  fn text_in(
    &mut self,
    _: Range<usize>,
    _: &mut Option<Range<usize>>,
    _: &mut Window,
    _: &mut App,
  ) -> Option<String> {
    None
  }
  fn insert(&mut self, _: Option<Range<usize>>, _: &str, _: &mut Window, _: &mut App) {}
  fn compose(
    &mut self,
    _: Option<Range<usize>>,
    _: &str,
    _: Option<Range<usize>>,
    _: &mut Window,
    _: &mut App,
  ) {
  }
  fn end_composition(&mut self, _: &mut Window, _: &mut App) {}
  fn rect_of(&mut self, _: Range<usize>, _: &mut Window, _: &mut App) -> Option<Rect> {
    None
  }
  fn index_at(
    &mut self,
    _: renderer::Point<renderer::Pixels>,
    _: &mut Window,
    _: &mut App,
  ) -> Option<usize> {
    None
  }

  fn event(&mut self, _: &Event, _: &mut Window, _: &mut App) {}
  fn window_changed(&mut self, _: &mut Window, _: &mut App) {}

  fn render(&mut self, _: &Tree, _: &mut Window, _: &mut App) -> Child {
    let red = (self.count % 128 + 64) as f32 / 255.;
    node()
      .size_full()
      .bg(Color {
        r: red,
        g: 0.,
        b: 0.,
        a: 1.,
      })
      .into()
  }

  fn frame(&mut self, window: &mut Window, _: &mut App) {
    if !self.animated {
      return;
    }
    self.samples.lock().unwrap().frames.push(Instant::now());
    if !self.running.load(Ordering::Acquire) {
      return;
    }
    self.count += 1;
    window.refresh();
    window.request_frame();
    if self.capture.swap(false, Ordering::AcqRel) {
      let samples = self.samples.clone();
      window.capture(move |image, _| {
        if let Err(error) = &image {
          eprintln!("GPU readback: {error:#}");
        }
        if let Ok(([width, height], pixels)) = image {
          let at = (height / 2 * width + width / 2) as usize * 4;
          if pixels[at] > 0 && pixels[at + 1] == 0 && pixels[at + 2] == 0 {
            samples.lock().unwrap().captures.push(Instant::now());
          }
        }
      });
    }
  }
}

fn stall(start: mpsc::Sender<Instant>) {
  let now = Instant::now();
  start.send(now).unwrap();
  while now.elapsed() < Duration::from_secs(1) {
    std::hint::spin_loop();
  }
}

fn main() {
  if !std::env::args().any(|arg| arg == "--ignored" || arg == "--include-ignored") {
    return;
  }
  std::thread::spawn(|| {
    std::thread::sleep(Duration::from_secs(30));
    eprintln!("window thread test timed out");
    std::process::exit(1);
  });
  let samples = Arc::<Mutex<Samples>>::default();
  let running = Arc::new(AtomicBool::new(true));
  let capture = Arc::new(AtomicBool::new(true));
  renderer::run(move || {
    renderer::activate(true);
    let (ready, pages) = mpsc::channel();
    let (start, starts) = mpsc::channel();
    for index in 0..2 {
      let (ready, start, samples, running) = (
        ready.clone(),
        start.clone(),
        samples.clone(),
        running.clone(),
      );
      let capture = capture.clone();
      renderer::spawn(move |app| {
        if index == 1 {
          let log = samples.clone();
          renderer::test_frames::on_present(move || {
            log.lock().unwrap().presents.push(Instant::now())
          });
        }
        let options = WindowOptions {
          bounds: Rect::new(
            point(px(20. + 240. * index as f32), px(90.)),
            size(px(190.), px(140.)),
          ),
          title: format!("Window thread test {index}"),
          ..WindowOptions::default()
        };
        app
          .open_window(options, move |_, _| {
            Box::new(Page {
              animated: index == 1,
              running,
              samples,
              count: 0,
              capture,
            })
          })
          .unwrap();
        if index == 0 {
          app.on_wake(move |_| stall(start.clone()));
        }
        ready.send((index, app.waker())).unwrap();
      });
    }
    std::thread::spawn(move || {
      let pages: Vec<_> = pages.iter().take(2).collect();
      let first = &pages.iter().find(|(index, _)| *index == 0).unwrap().1;
      let timeout = Instant::now();
      while samples.lock().unwrap().presents.len() < 3 && timeout.elapsed() < Duration::from_secs(8)
      {
        std::thread::sleep(Duration::from_millis(20));
      }
      if samples.lock().unwrap().presents.len() < 3 {
        eprintln!(
          "No steady presentation before the stall. This test requires a visible window on an unlocked display."
        );
        std::process::exit(1);
      }
      let mut ok = true;
      let mut baseline = 0;
      for phase in ["baseline", "main", "sibling"] {
        let from = match phase {
          "main" => {
            let start = start.clone();
            renderer::post_main(Box::new(move || stall(start)));
            starts.recv().unwrap()
          }
          "sibling" => {
            first.wake();
            starts.recv().unwrap()
          }
          _ => Instant::now(),
        };
        let end = from + Duration::from_secs(1);
        std::thread::sleep(Duration::from_millis(450));
        capture.store(true, Ordering::Release);
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
        let log = samples.lock().unwrap();
        let during = |at: &&Instant| **at >= from && **at < end;
        let frames = log.frames.iter().filter(during).count();
        let presents: Vec<_> = log.presents.iter().filter(during).copied().collect();
        let captures = log.captures.iter().filter(during).count();
        let mut times = vec![from];
        times.extend_from_slice(&presents);
        times.push(end);
        let gap = times
          .windows(2)
          .map(|pair| pair[1] - pair[0])
          .max()
          .unwrap();
        eprintln!(
          "{phase} frames={frames} presents={} gpu_readbacks={captures} max_gap_ms={:.1}",
          presents.len(),
          gap.as_secs_f64() * 1000.
        );
        if phase == "baseline" {
          baseline = presents.len();
        }
        ok &= captures > 0 && gap < Duration::from_millis(500) && presents.len() * 2 >= baseline;
      }
      running.store(false, Ordering::Release);
      std::thread::sleep(Duration::from_millis(400));
      let before = samples.lock().unwrap().presents.len();
      std::thread::sleep(Duration::from_secs(1));
      let idle = samples.lock().unwrap().presents.len() - before;
      eprintln!("idle presents={idle}");
      if !ok || idle != 0 {
        std::process::exit(1);
      }
      renderer::quit();
    });
  });
}
