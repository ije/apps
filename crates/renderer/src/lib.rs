mod app;
mod color;
mod control;
mod geometry;
mod gpu;
mod input;
mod platform;
mod style;
mod text;
#[cfg(debug_assertions)]
pub mod trace;

pub use app::window::node::{
  BlockMargins, Child, Hooks, Node, NodeCx, NodeKey, StandIn, TableRun, canvas, canvas_watching,
  canvas_within, layers, node, shared, text,
};
pub use app::window::scroll::ScrollEvent;
pub use app::window::scroll::{ScrollRef, scroll_moves};
pub use app::window::snap::{ScrollSnaps, Snap, SnapAlign, SnapArea};
pub use app::window::tree::{Slots, Tree};
pub use app::window::*;
pub use app::{App, THREAD_PER_APP, run, spawn};
pub use color::*;
pub use control::*;
pub use geometry::*;
pub use gpu::Snapshot;
pub(crate) use gpu::scene::Scene;
pub use gpu::scene::{Backdrop, BlendMode, ColorMatrix, Glass, PaintEffect, Space};
pub use gpu::scene::{Planes, RenderImage, Surface};
pub use input::*;
pub use platform::{
  CARET_BLINK, Timer, WindowChange, WindowControl, WindowId, WindowOptions, WindowState, activate,
  before_exit, control_size, native, post_main, post_main_after, prewarm, quit, sync_main,
  work_waiting,
};
#[cfg(target_os = "linux")]
pub use platform::{PREFER_X11, clipboard};
pub use style::*;
pub use taffy::CollapsibleMarginSet;
pub use text::{
  AdjustMetric, Caps, Decoration, DecorationStyle, Embedding, Emphasis, FaceRules, FloatBands,
  Font, FontId, FontStyle, FontWeight, Glyph, GlyphId, Hyphen, Hyphenation, Indent, InlineEdges,
  Line, Paragraph, Part, SOFT_HYPHEN, SUBPIXEL_STEPS, SharedString, SizeAdjust, TextAlign,
  TextLine, TextOverrides, TextRun, TextStyle, TextSystem, TextWrap, WhiteSpace, WordBreak,
  Wrapping, reorders, right_to_left, warm, widest_piece,
};
#[cfg(target_os = "macos")]
pub use text::{fallback_file, font_files};

/// Counts layout work for `APPS_TRACE_LAYOUT` in debug builds.
#[macro_export]
macro_rules! count {
  ($count:ident) => {{
    #[cfg(debug_assertions)]
    $crate::trace::add($crate::trace::Count::$count);
  }};
}

/// Runs a debug check without counting its layout work.
#[macro_export]
macro_rules! muted {
  ($run:expr) => {{
    #[cfg(debug_assertions)]
    let value = $crate::trace::muted(|| $run);
    #[cfg(not(debug_assertions))]
    let value = $run;
    value
  }};
}

/// True when images can be surfaces.
pub extern "C" fn supports_surfaces() -> bool {
  #[cfg(target_os = "linux")]
  {
    platform::SURFACES.load(std::sync::atomic::Ordering::Relaxed)
  }
  #[cfg(not(target_os = "linux"))]
  {
    false
  }
}

pub fn supports_glass() -> bool {
  #[cfg(target_os = "macos")]
  {
    platform::supports_glass()
  }
  #[cfg(not(target_os = "macos"))]
  {
    false
  }
}

#[cfg(feature = "test-frames")]
pub mod test_frames {
  use std::cell::OnceCell;
  thread_local! { static PRESENT: OnceCell<Box<dyn Fn()>> = const { OnceCell::new() }; }

  pub fn on_present(callback: impl Fn() + 'static) {
    PRESENT.with(|slot| assert!(slot.set(Box::new(callback)).is_ok()));
  }

  pub(crate) fn submitted() {
    PRESENT.with(|slot| {
      if let Some(callback) = slot.get() {
        callback();
      }
    });
  }
}
