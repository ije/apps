use crate::css;
use crate::css::properties::{Display, Overflow, Position, Prop};
use crate::dom::Document;
use std::rc::Rc;

pub(crate) const UNCULLABLE: u32 = 1;
pub(crate) const CHANGED: u32 = 2;
pub(crate) const MOVES_CONTENT: u32 = 4;
pub(crate) const OUT_OF_FLOW: u32 = 8;
pub(crate) const HIDDEN: u32 = 16;
pub(crate) const PLAIN_BLOCK: u32 = 32;
pub(crate) const DEFINITE_SIZE: u32 = 64;
pub(crate) const GEOMETRY_CHANGED: u32 = 128;
pub(crate) const CHILDREN_CHANGED: u32 = 256;
pub(crate) const READS_VIEWPORT: u32 = 512;
pub(crate) const COMPOSITED: u32 = 1024;
pub(crate) const TRANSFORMED: u32 = 2048;
// A `::before` or `::after` of the node animates only its opacity, so frames patch its layer.
pub(crate) const COMPOSITED_PSEUDO: u32 = 4096;
pub(crate) const ANIMATED: u32 = 8192;
// The box, or a box in it, reads boxes outside it at build without a record of the read.
pub(crate) const READS_LAST_FRAME: u32 = 16384;
pub(crate) const READS_HEIGHT: u32 = 32768;
// The box has `content-visibility: hidden` or `auto`, and can skip its contents.
pub(crate) const SKIPS: u32 = 65536;
// A `content-visibility: auto` box that shows its contents, or a box forced to show them, set each frame. Culling
// would keep its skipped size.
pub(crate) const SHOWN: u32 = 131072;
// The box is uncullable also inside a box that confines what it paints: replaced and drawable elements, fixed,
// sticky and anchored boxes, size containers and the focus.
pub(crate) const PINNED: u32 = 262144;
// The box, or a box in it, confines what uncullable boxes in it paint, so it can become a spacer. Its place then holds
// while none of the boxes in it changed.
pub(crate) const CONFINES: u32 = 524288;
// The box, or a box in it, resolves a value against its containing block at build, so a grid item around it takes
// the area of its last layout as its containing block.
pub(crate) const READS_BLOCK: u32 = 1048576;
// The box, or a box in it, has percent padding or side margins, which the build resolves in pixels outside a grid area.
pub(crate) const READS_EDGES: u32 = 2097152;
// Like `READS_LAST_FRAME`, but the reads stay in the parent of the box, or in its table: list items, table parts,
// `details` and `fieldset` with their `summary` and `legend`. Such a box builds again only when its context changed.
pub(crate) const READS_AROUND: u32 = 4194304;

// The revision of the box that its place holds for.
pub(crate) fn revision(info: Info) -> u64 {
  match info.flags & CONFINES {
    0 => info.revision,
    _ => info.revision.max(info.subtree),
  }
}

// The box can skip its contents, or remember its size for `contain-intrinsic-size: auto`. Like in Chrome, tables
// show their contents.
pub(crate) fn skippable(tag: &str, style: &css::properties::Style) -> bool {
  (matches!(style.get(Prop::CONTENT_VISIBILITY), Some("hidden" | "auto"))
    || [
      Prop::CONTAIN_INTRINSIC_WIDTH,
      Prop::CONTAIN_INTRINSIC_HEIGHT,
    ]
    .into_iter()
    .any(|prop| {
      style
        .get(prop)
        .is_some_and(|value| value.starts_with("auto"))
    }))
    && !tag.starts_with('#')
    && tag != "table"
    && !replaced(tag)
    && matches!(
      style.display(),
      Some(
        Display::Block
          | Display::InlineBlock
          | Display::Flex
          | Display::InlineFlex
          | Display::Grid
          | Display::InlineGrid
          | Display::FlowRoot
          | Display::ListItem
          | Display::WebkitBox
          | Display::WebkitInlineBox
      )
    )
}

// The box skips its contents: with `content-visibility: hidden`, or `auto` until it comes near the view.
pub(crate) fn skips(
  flags: u32,
  style: &css::properties::Style,
  id: usize,
  measured: &super::measure::Measurements,
  forced: bool,
) -> bool {
  flags & SKIPS != 0
    && !(forced && measured.forced.contains(&id))
    && match style.get(Prop::CONTENT_VISIBILITY) {
      Some("hidden") => true,
      Some("auto") => measured.shown.get(&id) != Some(&true),
      _ => false,
    }
}

// The box skips its contents, so they are not rendered. Its flags of the last layout hold while its style is the
// same. Without `forced`, also the boxes that show their contents only for the geometry that a script reads.
pub(crate) fn skipping(
  doc: &Document,
  layout: &super::Layout,
  styles: &crate::style::ComputedStyles,
  id: usize,
  forced: bool,
) -> bool {
  let style = &styles.values[id];
  let flags = match layout.layout_nodes.get(id).and_then(Option::as_ref) {
    Some(old) if Rc::ptr_eq(&old.style, style) => old.flags,
    _ => u32::from(skippable(&doc.nodes[id].tag, style)) * SKIPS,
  };
  skips(flags, style, id, &layout.measurements, forced)
}

pub(crate) fn viewed(style: &css::properties::Style) -> bool {
  (style.iter()).any(|(prop, value)| {
    let bytes = value.as_bytes();
    !prop.is_custom()
      && (css::value::units::reads_viewport(value)
        || memchr::memchr2_iter(b'q', b'Q', bytes)
          .any(|at| at > 0 && bytes[at - 1].eq_ignore_ascii_case(&b'c')))
  })
}

// Percent padding and side margins that layout resolves inside a grid item, as they are not read at build there.
// The tag and pseudo-elements of the box must allow it too (`plain_tag`).
pub(crate) fn relative_edges(style: &css::properties::Style) -> bool {
  let is = |prop, values: &[&str]| style.get(prop).is_none_or(|value| values.contains(&value));
  matches!(style.display(), None | Some(Display::Block | Display::FlowRoot | Display::Flex | Display::Grid))
    && matches!(style.position(), None | Some(Position::Static | Position::Relative))
    && style.overflow().into_iter().flatten().all(|value| value == Overflow::Visible)
    && is(Prop::CONTAINER_TYPE, &["normal"])
    && is(Prop::CONTENT_VISIBILITY, &["visible"])
    && is(Prop::WRITING_MODE, &["horizontal-tb"])
    && style
      .get(Prop::TEXT_INDENT)
      .is_none_or(|value| !value.contains('%'))
    // Layout adds the padding to a size of the content box, or measures a content keyword width with it, but the
    // build adds it to keywords and bounds in pixels.
    && (style.get(Prop::BOX_SIZING) == Some("border-box")
      || {
        let keyword = style
          .get(Prop::WIDTH)
          .is_some_and(|value| matches!(value, "min-content" | "max-content" | "fit-content"));
        [
          Prop::WIDTH,
          Prop::MIN_WIDTH,
          Prop::MAX_WIDTH,
          Prop::HEIGHT,
          Prop::MIN_HEIGHT,
          Prop::MAX_HEIGHT,
        ]
        .into_iter()
        .all(|prop| {
          style.get(prop).is_none_or(|value| match prop {
            Prop::WIDTH if keyword => true,
            Prop::HEIGHT | Prop::MIN_HEIGHT | Prop::MAX_HEIGHT if keyword => {
              matches!(value, "auto" | "none")
            }
            _ => !["min(", "max(", "clamp(", "content", "stretch", "fill"]
              .iter()
              .any(|word| value.contains(word)),
          })
        })
      }
      || (css::properties::PADDING.iter())
        .all(|&prop| style.get(prop).is_none_or(|value| !value.contains('%'))))
}

pub(crate) fn plain_tag(tag: &str) -> bool {
  !tag.starts_with('#')
    && !replaced(tag)
    && !matches!(
      tag,
      "img"
        | "svg"
        | "input"
        | "textarea"
        | "select"
        | "button"
        | "progress"
        | "meter"
        | "fieldset"
        | "legend"
        | "details"
        | "summary"
        | "audio"
        | "terminal"
        | "html"
        | "body"
    )
}

pub(crate) fn reads_block(style: &css::properties::Style) -> bool {
  let display = style.display().unwrap_or(Display::Inline);
  let edges = std::cell::OnceCell::new();
  // A sticky box takes its insets in pixels. Layout resolves the insets of other boxes against their parent, and
  // the build against the last layout of another containing block.
  let positioned = style.position() == Some(Position::Sticky);
  let corners = [
    Prop::BORDER_TOP_LEFT_RADIUS,
    Prop::BORDER_TOP_RIGHT_RADIUS,
    Prop::BORDER_BOTTOM_LEFT_RADIUS,
    Prop::BORDER_BOTTOM_RIGHT_RADIUS,
  ];
  // Warning: this runs for each restyled box, so the value scans come after the cheap tests of the property.
  (style.iter()).any(|(prop, value)| {
    let edge = css::properties::PADDING.contains(&prop)
      || matches!(prop, Prop::MARGIN_LEFT | Prop::MARGIN_RIGHT);
    // Layout resolves percent widths, and the percent heights of blocks. Plain percentages of a radius are of the
    // box itself, and the ones of a basis are for layout.
    let percent = match prop {
      Prop::HEIGHT | Prop::MIN_HEIGHT | Prop::MAX_HEIGHT => display.is_inline(),
      Prop::MARGIN_TOP
      | Prop::MARGIN_BOTTOM
      | Prop::TEXT_INDENT
      | Prop::ROW_GAP
      | Prop::COLUMN_GAP
      | Prop::SHAPE_MARGIN
      | Prop::SHAPE_OUTSIDE => true,
      _ => {
        edge
          || positioned && css::properties::INSETS.contains(&prop)
          || (corners.contains(&prop) || prop == Prop::FLEX_BASIS) && value.contains('(')
      }
    };
    // Warning: the build of a box with a size of its content box reads its padding in pixels, also where layout
    // resolves that padding.
    percent
      && value.contains('%')
      && (!edge
        || *edges.get_or_init(|| {
          !relative_edges(style)
            || style.get(Prop::BOX_SIZING) != Some("border-box")
              && (css::properties::PADDING.iter())
                .any(|&prop| style.get(prop).is_some_and(|value| value.contains('%')))
              && [
                Prop::WIDTH,
                Prop::MIN_WIDTH,
                Prop::MAX_WIDTH,
                Prop::HEIGHT,
                Prop::MIN_HEIGHT,
                Prop::MAX_HEIGHT,
              ]
              .into_iter()
              .any(|prop| style.get(prop).is_some_and(|value| !matches!(value, "auto" | "none")))
        }))
      || matches!(
        prop,
        Prop::WIDTH
          | Prop::MIN_WIDTH
          | Prop::MAX_WIDTH
          | Prop::HEIGHT
          | Prop::MIN_HEIGHT
          | Prop::MAX_HEIGHT
          | Prop::FLEX_BASIS
      ) && (value.starts_with("calc-size(")
        || matches!(value.as_ref(), "stretch" | "-webkit-fill-available")
        || matches!(prop, Prop::MIN_WIDTH | Prop::MAX_WIDTH) && value.as_ref() == "fit-content")
      // Warning: the build resolves percentages in pixels in math functions other than `calc()`, and other than
      // `min()`, `max()` and `clamp()` of sizes.
      || {
        let names: &[&str] = match prop {
          Prop::WIDTH
          | Prop::MIN_WIDTH
          | Prop::MAX_WIDTH
          | Prop::HEIGHT
          | Prop::MIN_HEIGHT
          | Prop::MAX_HEIGHT => &["calc", "min", "max", "clamp"],
          _ if css::properties::INSETS.contains(&prop) => &["calc"],
          _ => &[],
        };
        !names.is_empty()
          && value.contains('%')
          && (value.split('(').rev().skip(1))
            .any(|head| !names.iter().any(|name| head.ends_with(name)))
      }
  }) || display.is_grid()
    && style
      .get(Prop::ASPECT_RATIO)
      .is_some_and(|value| value != "auto")
    || [Prop::COLUMN_COUNT, Prop::COLUMN_WIDTH]
      .into_iter()
      .any(|prop| style.get(prop).is_some_and(|value| value != "auto"))
}

pub(crate) fn reads_height(style: &css::properties::Style) -> bool {
  [
        Prop::HEIGHT,
        Prop::MIN_HEIGHT,
        Prop::MAX_HEIGHT,
        Prop::FLEX_BASIS,
        Prop::TOP,
        Prop::BOTTOM,
        Prop::ROW_GAP,
        Prop::BORDER_TOP_LEFT_RADIUS,
        Prop::BORDER_TOP_RIGHT_RADIUS,
        Prop::BORDER_BOTTOM_LEFT_RADIUS,
        Prop::BORDER_BOTTOM_RIGHT_RADIUS,
    ]
    .into_iter()
    .any(|prop| {
        style.get(prop).is_some_and(|value| {
            // Layout resolves a plain percentage of a basis.
            value.contains('%') && !(prop == Prop::FLEX_BASIS && !value.contains('('))
                || value.starts_with("calc-size(")
                || value.contains("content")
                || matches!(value, "stretch" | "-webkit-fill-available")
        })
    })
        // A box with vertical lines takes its room from the height.
        || style
            .get(Prop::WRITING_MODE)
            .is_some_and(|value| !value.starts_with("horizontal"))
        || style
            .position()
            .is_some_and(Position::is_absolute)
            && [Prop::TOP, Prop::BOTTOM]
                .into_iter()
                .all(|prop| style.get(prop).is_some_and(|value| value != "auto"))
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Info {
  pub(crate) revision: u64,
  pub(crate) subtree: u64,
  // The revision of the box itself, without the boxes in it.
  pub(crate) shell: u64,
  pub(crate) flags: u32,
}

// Whether a box reads its parent or its table at build, as `READS_AROUND` says.
pub(crate) fn reads_around(tag: &str, display: Display, role: u16) -> bool {
  matches!(display, Display::ListItem | Display::InlineTable)
    || display.is_table()
    || matches!(
      tag,
      "fieldset"
        | "legend"
        | "details"
        | "summary"
        | "li"
        | "table"
        | "caption"
        | "colgroup"
        | "col"
    )
    || crate::style::table_box(role)
    || role == crate::style::CAPTION
}

#[derive(Default)]
pub(crate) struct Cull {
  pub(crate) info: Vec<Info>,
  // The nodes of the last change pass that changed, with their ancestors, or `None` when any node can have changed.
  pub(crate) touched: Option<Vec<usize>>,
  pub(crate) placed: Vec<(u64, [f32; 2], [f32; 4])>,
  pub(crate) widths: rustc_hash::FxHashMap<usize, [f32; 2]>,
  pub(crate) enabled: bool,
  pub(crate) frame: [f32; 4],
  pub(crate) resized: bool,
  pub(crate) resizing: Option<std::time::Instant>,
  pub(crate) since: u64,
  pub(crate) offsets: rustc_hash::FxHashMap<usize, renderer::Point<renderer::Pixels>>,
  pub(crate) visible: Vec<bool>,
  pub(crate) walk: crate::dom::Walk,
  pub(crate) parents: Vec<u32>,
  pub(crate) painted: Vec<usize>,
  // Set frame flags only on listed nodes, unless None. Only those flags clear next frame.
  pub(crate) fresh: Option<Vec<usize>>,
  pub(crate) marked: Vec<bool>,
  pub(crate) cascaded: bool,
  pub(crate) cells: Vec<usize>,
  // 1 for a node in `cells`, 2 in `canvases`, 3 in `iframes`.
  pub(crate) kinds: Vec<u8>,
  pub(crate) canvases: Vec<usize>,
  pub(crate) iframes: Vec<usize>,
  pub(crate) seen: Option<(u64, Option<usize>, Rc<crate::style::ComputedStyles>)>,
  // The nodes whose animated values the last frame swapped in. `seen` holds their cascade values, so the next
  // frame visits them, also when their animation ended.
  pub(crate) swapped: Vec<usize>,
  // The `<svg>` boxes that paint farther than the cull margin outside their box, so no box around them becomes a
  // spacer, and the ones that changed since the last frame.
  pub(crate) spills: rustc_hash::FxHashSet<usize>,
  pub(crate) respilled: Vec<usize>,
  pub(crate) subtrees: Subtrees,
  pub(crate) scrolled: rustc_hash::FxHashMap<usize, f32>,
  pub(crate) reskipped: bool,
  pub(crate) spaced: rustc_hash::FxHashMap<usize, Spaced>,
  pub(crate) woke: rustc_hash::FxHashSet<usize>,
}

// Warning: the tree no longer has the boxes that a spacer stands for, so their sizes, and the styles that a grid reads
// of an item, stay here.
#[derive(Default)]
pub(crate) struct Spaced {
  pub(crate) block: Option<renderer::BlockMargins>,
  pub(crate) sizes: [f32; 10],
  pub(crate) item: Option<Rc<Item>>,
  pub(crate) missed: Rc<std::cell::Cell<u8>>,
  // A hash of what the last spacer of the item got, so a build that would make the same spacer keeps it.
  pub(crate) built: u64,
}

pub(crate) type Item = (
  Option<Rc<renderer::GridCell>>,
  [renderer::Edges<renderer::Length>; 2],
  renderer::Edges<renderer::Pixels>,
  [renderer::Size<renderer::Length>; 3],
  renderer::Point<renderer::Overflow>,
  [Option<renderer::AlignItems>; 2],
);

pub(crate) type Subtrees = (u64, rustc_hash::FxHashMap<usize, Vec<usize>>);

impl Cull {
  pub(crate) fn trim(&mut self, len: usize) {
    self.placed.truncate(len);
    self.placed.shrink_to_fit();
    self.walk = Default::default();
    self.parents = Vec::new();
    self.spaced.retain(|&id, _| id < len);
    self.spaced.shrink_to_fit();
    self.woke.retain(|&id| id < len);
    self.cells = Vec::new();
    self.kinds = Vec::new();
    self.marked = Vec::new();
    if self.info.len() > len {
      self.info.truncate(len);
      self.info.shrink_to_fit();
      self.visible.truncate(len);
      self.visible.shrink_to_fit();
      self.seen = None;
    }
  }
}

#[derive(Clone)]
pub(crate) struct Zone {
  pub(crate) reshaped: bool,
  pub(crate) top: f32,
  pub(crate) bottom: f32,
  pub(crate) clips: Vec<usize>,
  pub(crate) resized: bool,
  // Warning: a box that this frame built or changed has records of a layout that later passes of the frame can ask
  // other questions, so it becomes a spacer only from the next frame.
  pub(crate) since: u64,
}

impl Zone {
  pub(crate) fn visible(
    &self,
    bounds: &crate::dom::LayoutMirror,
    window: &renderer::Window,
  ) -> [f32; 2] {
    self.clips.iter().filter_map(|clip| bounds.get(clip)).fold(
      [0., f32::from(window.viewport_size().height)],
      |[low, high], rect| [low.max(rect[1]), high.min(rect[1] + rect[3])],
    )
  }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Run {
  pub(crate) block: Option<renderer::BlockMargins>,
  pub(crate) members: Vec<usize>,
  pub(crate) tops: Vec<[f32; 2]>,
  pub(crate) top: f32,
  pub(crate) height: f32,
  pub(crate) width: f32,
  pub(crate) contents: [f32; 10],
  pub(crate) margins: [f32; 2],
  pub(crate) watch: Vec<(usize, f32)>,
  // The clear flow bits of the first block, which the spacer keeps, as clearance places it below floats.
  pub(crate) clear: u8,
}

// The property changes only how the box paints.
pub(crate) fn paints(prop: Prop) -> bool {
  fn rule(prop: Prop) -> bool {
    let name = prop.name();
    prop.is_custom()
      || [
        "background",
        "outline",
        "text-decoration",
        "transition",
        "animation",
        "mask",
        "-webkit-mask",
        "fill",
        "stroke",
      ]
      .iter()
      .any(|prefix| name.starts_with(prefix))
      || name.starts_with("border-") && name.ends_with("-color")
      || matches!(
        prop,
        Prop::COLOR
          | Prop::OPACITY
          | Prop::VISIBILITY
          | Prop::CURSOR
          | Prop::BOX_SHADOW
          | Prop::TEXT_SHADOW
          | Prop::CARET_ANIMATION
          | Prop::CARET_COLOR
          | Prop::CARET_SHAPE
          | Prop::ACCENT_COLOR
          | Prop::FILTER
          | Prop::BACKDROP_FILTER
          | Prop::WEBKIT_BACKDROP_FILTER
          | Prop::MIX_BLEND_MODE
          | Prop::ISOLATION
          | Prop::CLIP_PATH
          | Prop::POINTER_EVENTS
          | Prop::USER_SELECT
          | Prop::WEBKIT_USER_SELECT
          | Prop::Z_INDEX
          | Prop::TRANSFORM
          | Prop::TRANSFORM_ORIGIN
          | Prop::OFFSET_ANCHOR
          | Prop::OFFSET_DISTANCE
          | Prop::OFFSET_PATH
          | Prop::OFFSET_POSITION
          | Prop::OFFSET_ROTATE
          | Prop::TRANSLATE
          | Prop::ROTATE
          | Prop::SCALE
          | Prop::PERSPECTIVE
          | Prop::PERSPECTIVE_ORIGIN
          | Prop::BACKFACE_VISIBILITY
          | Prop::WILL_CHANGE
          | Prop::WEBKIT_TAP_HIGHLIGHT_COLOR
          | Prop::WEBKIT_FONT_SMOOTHING
          | Prop::MOZ_OSX_FONT_SMOOTHING
      )
  }
  static PAINT: std::sync::LazyLock<Vec<bool>> = std::sync::LazyLock::new(|| {
    Prop::names()
      .iter()
      .map(|name| rule(Prop::new(name)))
      .collect()
  });
  prop
    .index()
    .map_or_else(|| rule(prop), |index| PAINT[index])
}

pub(crate) fn cosmetic(old: &css::properties::Style, new: &css::properties::Style) -> bool {
  let (mut a, mut b) = (old.iter().peekable(), new.iter().peekable());
  loop {
    let name = match (a.peek().copied(), b.peek().copied()) {
      (None, None) => return true,
      (Some((x, u)), Some((y, v))) if x == y => {
        a.next();
        b.next();
        if u == v {
          continue;
        }
        x
      }
      (Some((x, _)), Some((y, _))) if x < y => {
        a.next();
        x
      }
      (Some((x, _)), None) => {
        a.next();
        x
      }
      (_, Some((y, _))) => {
        b.next();
        y
      }
    };
    if !paints(name) {
      return false;
    }
  }
}

pub(crate) fn content(
  node: &crate::dom::Node,
  style: &crate::css::properties::Style,
) -> (u64, u64) {
  use std::hash::{BuildHasher, Hash, Hasher};
  let mut shape = rustc_hash::FxHasher::default();
  node.tag.hash(&mut shape);
  node.text.hash(&mut shape);
  // Exclude field values from revisions: element::kept::Patch rebuilds changed fields in place.
  // The fields of a date or time depend on its value, so its size does too.
  if !super::size::text_field(node, style) || super::temporal::temporal(node) {
    node.value.hash(&mut shape);
  }
  (node.state & (crate::dom::CHECKED | crate::dom::DIRTY | crate::dom::BROKEN)).hash(&mut shape);
  let mut own = shape.finish();
  // Exclude class and style attributes: computed styles track their effects without invalidating layout for
  // paint-only changes.
  let mut attrs = rustc_hash::FxHasher::default();
  for pair in node.attrs.iter() {
    let name = pair.0.as_str();
    if !matches!(name, "class" | "style") {
      pair.hash(&mut attrs);
    }
    if !(matches!(name, "class" | "style" | "id" | "title")
      || name.starts_with("data-")
      || name.starts_with("aria-"))
    {
      own = own.wrapping_add(rustc_hash::FxBuildHasher.hash_one(pair));
    }
  }
  (own, attrs.finish())
}

pub(crate) fn replaced(tag: &str) -> bool {
  matches!(
    tag,
    "iframe" | "webview" | "canvas" | "video" | "embed" | "object"
  )
}

pub(crate) fn flags(
  tag: &str,
  style: &css::properties::Style,
  units: &css::value::units::Lengths,
  margin: f32,
) -> u32 {
  let display = style.display().unwrap_or(Display::Inline);
  let position = style.position().unwrap_or(Position::Static);
  let auto = |prop| style.get(prop).is_none_or(|value| value == "auto");
  let turned = style
    .get(Prop::WRITING_MODE)
    .is_some_and(|value| value.starts_with("vertical") || value.starts_with("sideways"));
  let moved = super::super::effects::establishes(style).transformed || turned;
  let pinned = replaced(tag)
        // The page can draw all of a drawable element, also the parts far from the view.
        || style.get(Prop::CANVAS_CONTENT) == Some("drawable")
        || matches!(position, Position::Fixed | Position::Sticky)
        || position == Position::Absolute
            && (style.contains(Prop::POSITION_ANCHOR)
                || style.contains(Prop::POSITION_AREA)
                || [Prop::TOP, Prop::RIGHT, Prop::BOTTOM, Prop::LEFT]
                    .into_iter()
                    .any(|prop| style.get(prop).is_some_and(|value| value.contains("anchor"))))
        || style
            .get(Prop::CONTAINER_TYPE)
            .is_some_and(|value| value != "normal");
  let blocked = moved
        || pinned
        || position == Position::Absolute
        // A float can hang out of its block into the boxes after it, so no block around it becomes a spacer.
        || style.get(Prop::FLOAT).is_some_and(|value| value != "none")
        || style.get(Prop::BOX_SHADOW).is_some_and(|value| {
            css::value::box_shadows(units, value, false).iter().any(|shadow| {
                f32::from(shadow.offset.y.abs() + shadow.blur_radius + shadow.spread_radius)
                    >= margin
            })
        });
  let solid = !tag.starts_with('#')
    && !display.is_inline()
    && !matches!(display, Display::Contents | Display::None)
    && style.get(Prop::FLOAT).is_none_or(|value| value == "none")
    && (position == Position::Static
      || position == Position::Relative
        && [Prop::TOP, Prop::RIGHT, Prop::BOTTOM, Prop::LEFT]
          .into_iter()
          .all(auto))
    && [Prop::MARGIN_TOP, Prop::MARGIN_BOTTOM]
      .into_iter()
      .all(|name| style.get(name).is_none_or(|value| value != "auto"))
    && style
      .get(Prop::FLEX_GROW)
      .is_none_or(|value| value.parse::<f32>().is_ok_and(|grow| grow == 0.))
    && style
      .get(Prop::ALIGN_SELF)
      .is_none_or(|value| !value.contains("baseline"))
    && ![
      Prop::HEIGHT,
      Prop::MIN_HEIGHT,
      Prop::MAX_HEIGHT,
      Prop::FLEX_BASIS,
    ]
    .into_iter()
    .any(|name| style.get(name).is_some_and(|value| value.contains('%')));
  let framed = !reads_around("", display, 0)
    && !matches!(
      display,
      Display::Block
        | Display::Inline
        | Display::InlineBlock
        | Display::Flex
        | Display::InlineFlex
        | Display::Grid
        | Display::InlineGrid
        | Display::FlowRoot
        | Display::Contents
        | Display::None
    )
    || [
      Prop::FILTER,
      Prop::WEBKIT_FILTER,
      Prop::CLIP_PATH,
      Prop::WEBKIT_CLIP_PATH,
      Prop::MASK_IMAGE,
      Prop::WEBKIT_MASK_IMAGE,
      Prop::BACKDROP_FILTER,
      Prop::WEBKIT_BACKDROP_FILTER,
    ]
    .into_iter()
    .any(|prop| style.get(prop).is_some_and(|value| value.contains("url(")))
    || crate::style::COUNTERS
      .into_iter()
      .any(|prop| style.get(prop).is_some_and(|value| value != "none"))
    || [Prop::COLUMN_COUNT, Prop::COLUMN_WIDTH]
      .into_iter()
      .any(|prop| style.get(prop).is_some_and(|value| value != "auto"));
  [
    (moved, MOVES_CONTENT),
    (blocked, UNCULLABLE),
    (pinned, PINNED),
    (framed, READS_LAST_FRAME),
    (
      display == Display::None || position.is_absolute(),
      OUT_OF_FLOW,
    ),
    (display == Display::None, HIDDEN),
    (solid, PLAIN_BLOCK),
    (
      !auto(Prop::HEIGHT) || !auto(Prop::FLEX_BASIS),
      DEFINITE_SIZE,
    ),
    (reads_height(style), READS_HEIGHT),
    (reads_block(style), READS_BLOCK),
    (
      (css::properties::PADDING.iter())
        .chain(&[Prop::MARGIN_LEFT, Prop::MARGIN_RIGHT])
        .any(|&prop| style.get(prop).is_some_and(|value| value.contains('%'))),
      READS_EDGES,
    ),
    (skippable(tag, style), SKIPS),
    (
      // Turned boxes take the viewport height as room, and emphasis marks take margins as percentages of its width.
      // Container units take the viewport without a container.
      turned
        || style
          .get(Prop::TEXT_EMPHASIS_STYLE)
          .is_some_and(|value| value != "none")
        || viewed(style),
      READS_VIEWPORT,
    ),
  ]
  .into_iter()
  .fold(0, |flags, (on, bit)| if on { flags | bit } else { flags })
}

// The box clips the boxes in it on both axes and contains their absolute boxes, so it confines what they paint
// outside their own boxes.
pub(crate) fn confines(tag: &str, style: &css::properties::Style) -> bool {
  !matches!(tag, "html" | "body")
    && matches!(
      style.display(),
      Some(
        Display::Block
          | Display::InlineBlock
          | Display::Flex
          | Display::InlineFlex
          | Display::Grid
          | Display::InlineGrid
          | Display::FlowRoot
      )
    )
    && matches!(
      style.position(),
      Some(Position::Relative | Position::Absolute | Position::Sticky)
    )
    && style
      .overflow()
      .into_iter()
      .all(|axis| axis.is_some_and(|value| value != Overflow::Visible))
    && !style.contains(Prop::OVERFLOW_CLIP_MARGIN)
}

pub(crate) fn member(
  info: Info,
  (placed, [width, _], margins): (u64, [f32; 2], [f32; 4]),
  bounds: Option<&[f32; 4]>,
  zone: &Zone,
  margin: f32,
  flex: bool,
) -> Option<([f32; 4], [f32; 2])> {
  let fits = info.flags & (UNCULLABLE | PLAIN_BLOCK | SHOWN) == PLAIN_BLOCK
    && (!flex || info.flags & DEFINITE_SIZE == 0)
    && (!zone.resized || info.flags & READS_VIEWPORT == 0);
  if !fits || info.revision == 0 || placed != revision(info) || revision(info) >= zone.since {
    return None;
  }
  let [x, y, _, height] = *bounds?;
  (y + height < zone.top - margin || y > zone.bottom + margin)
    .then_some(([x, y, width, height], [margins[0], margins[2]]))
}

pub(crate) fn plan(
  children: &[usize],
  shown: impl Fn(usize) -> bool,
  mut member: impl FnMut(usize) -> Option<([f32; 4], [f32; 2], u8, Option<renderer::BlockMargins>)>,
  gap: f32,
) -> (Vec<usize>, Vec<Option<Run>>) {
  let mut slots = vec![0; children.len()];
  let mut runs: Vec<Option<Run>> = Vec::new();
  let mut open = false;
  for (index, &child) in children.iter().enumerate() {
    if !shown(index) {
      continue;
    }
    let Some(([_, y, width, height], margins, clear, block)) = member(child) else {
      open = false;
      continue;
    };
    // A cleared block starts a run, so the spacer of the run can place it below floats.
    match runs.last_mut().and_then(Option::as_mut).filter(|run| {
      if !open || clear != 0 {
        return false;
      }
      let space = match (run.block, block) {
        // Warning: the position of a leading empty block depends on the margins before the run.
        (Some(last), Some(next))
          if !last.through
            && last.scale == next.scale
            && y >= run.top
            && (next.through || y + height >= run.top + run.height) =>
        {
          last.edges[1].collapse_with_set(next.edges[0]).resolve() / last.scale
        }
        (None, None) => run.margins[1] + margins[0],
        _ => return false,
      };
      (y - run.top - run.height - gap - space).abs() <= 0.5
    }) {
      Some(run) => {
        run.members.push(child);
        run.tops.push([y - run.top, height]);
        if !block.is_some_and(|block| block.through) {
          run.height = y + height - run.top;
        }
        run.width = run.width.max(width);
        run.margins[1] = margins[1];
        if let (Some(run), Some(next)) = (&mut run.block, block) {
          run.edges[1] = if next.through {
            run.edges[1]
              .collapse_with_set(next.edges[0])
              .collapse_with_set(next.edges[1])
          } else {
            next.edges[1]
          };
        }
      }
      None => runs.push(Some(Run {
        block,
        members: vec![child],
        tops: vec![[0., height]],
        top: y,
        height,
        width,
        contents: [0.; 10],
        margins,
        watch: Vec::new(),
        clear,
      })),
    }
    open = true;
    slots[index] = runs.len();
  }
  (slots, runs)
}

pub(crate) fn lines(
  children: &[usize],
  shown: impl Fn(usize) -> bool,
  mut item: impl FnMut(usize) -> Option<(bool, [f32; 4])>,
  gap: f32,
) -> (Vec<usize>, Vec<Option<Run>>) {
  let mut lines: Vec<(Vec<usize>, bool, [f32; 2])> = Vec::new();
  let mut right = f32::MIN;
  for (index, &child) in children.iter().enumerate() {
    if !shown(index) {
      continue;
    }
    let Some((member, [left, top, end, bottom])) =
      item(child).filter(|(_, [left, _, end, _])| end > left)
    else {
      // The open line may end elsewhere, and a zero width box could share a line with a spacer.
      lines.pop();
      break;
    };
    match lines.last_mut().filter(|_| left >= right - 0.5) {
      Some(line) => {
        line.0.push(index);
        line.1 &= member;
        line.2 = [line.2[0].min(top), line.2[1].max(bottom)];
      }
      None => lines.push((vec![index], member, [top, bottom])),
    }
    right = end;
  }
  let mut slots = vec![0; children.len()];
  let mut runs: Vec<Option<Run>> = Vec::new();
  let mut open = false;
  for (indexes, members, [top, bottom]) in lines {
    if !members {
      open = false;
      continue;
    }
    let ids = indexes.iter().map(|&index| children[index]);
    match runs
      .last_mut()
      .and_then(Option::as_mut)
      .filter(|run| open && (top - run.top - run.height - gap).abs() <= 0.5)
    {
      Some(run) => {
        let at = [top - run.top, bottom - top];
        run.tops.extend(ids.clone().map(|_| at));
        run.members.extend(ids);
        run.height = bottom - run.top;
      }
      None => runs.push(Some(Run {
        block: None,
        tops: ids.clone().map(|_| [0., bottom - top]).collect(),
        members: ids.collect(),
        top,
        height: bottom - top,
        width: 0.,
        contents: [0.; 10],
        margins: [0.; 2],
        watch: Vec::new(),
        clear: 0,
      })),
    }
    open = true;
    for index in indexes {
      slots[index] = runs.len();
    }
  }
  (slots, runs)
}

pub(crate) fn shift(
  doc: &Document,
  shadows: &rustc_hash::FxHashMap<usize, usize>,
  subtrees: &mut Subtrees,
  bounds: &mut crate::dom::LayoutMirror,
  roots: &[usize],
  [x, y]: [f32; 2],
) {
  if subtrees.0 != doc.nodes.tree() {
    subtrees.0 = doc.nodes.tree();
    subtrees.1.clear();
  }
  for &root in roots {
    let nodes = subtrees.1.entry(root).or_insert_with(|| {
      let (mut nodes, mut pending) = (Vec::new(), vec![root]);
      while let Some(id) = pending.pop() {
        nodes.push(id);
        pending.extend(
          doc
            .nodes
            .get(id)
            .into_iter()
            .flat_map(|node| &node.children),
        );
        pending.extend(shadows.get(&id));
      }
      nodes
    });
    for id in nodes {
      if let Some(rect) = bounds.get_mut(id) {
        rect[0] += x;
        rect[1] += y;
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::collections::HashMap;

  fn page(
    html: &str,
  ) -> (
    Document,
    Rc<crate::style::ComputedStyles>,
    impl Fn(&str) -> usize,
  ) {
    let mut doc = Document::parse(html);
    let styles = crate::render::PageState::default().restyle(&mut doc, [800., 600.]);
    let ids: HashMap<String, usize> = (0..doc.nodes.len())
      .filter_map(|id| Some((doc.nodes[id].attrs.get("id")?.clone(), id)))
      .collect();
    (doc, styles, move |name: &str| ids[name])
  }

  #[test]
  fn viewport_units_read_the_viewport_in_any_case() {
    let (doc, styles, id) = page(
      "<div id=a style='width:10VW'></div><div id=b style='height:10Vh'></div>\
       <div id=c style='margin:1Dvmin'></div><div id=d style='width:10px'></div>\
       <div id=e style='width:calc-size(auto,size + 1CQMin)'></div>",
    );
    for (name, reads) in [
      ("a", true),
      ("b", true),
      ("c", true),
      ("d", false),
      ("e", true),
    ] {
      let node = id(name);
      let flags = super::flags(
        &doc.nodes[node].tag,
        &styles.values[node],
        &styles.lengths[node],
        600.,
      );
      assert_eq!(flags & READS_VIEWPORT != 0, reads, "{name}");
    }
  }

  #[test]
  fn boxes_read_their_containing_block_where_the_build_resolves_it() {
    let (doc, styles, id) = page(
      "<div id=a style='margin:0 10%;padding:5%'></div><div id=i style='width:50%;height:20%'></div>\
       <div id=b style='padding-left:5%;width:50%'></div><div id=c style='margin-top:10%'></div>\
       <div id=d style='width:fit-content'></div><span id=e style='display:inline-block;height:50%'></span>\
       <div id=f style='box-sizing:border-box;padding-left:5%;width:50%'></div>\
       <div id=g style='overflow:auto;padding:5%'></div><div id=h style='width:10cqw'></div>\
       <div id=j style='position:absolute;left:50%;top:10%'></div><div id=k style='position:sticky;top:10%'></div>\
       <div id=l style='--w:50%;background:linear-gradient(red 10%, blue)'></div>\
       <div id=m style='border-radius:calc(10% + 1px)'></div><div id=n style='border-radius:10%'></div>\
       <div id=o style='width:round(down, 68%, 10px)'></div><div id=p style='width:min(50%, 100px)'></div>\
       <div id=q style='position:absolute;left:max(10%, 5px)'></div><div id=r style='position:absolute;left:calc(10% + 5px)'></div>\
       <div id=s style='min-width:min-content;max-width:max-content;height:fit-content'></div>\
       <div id=t style='min-width:fit-content'></div><div id=u style='width:calc-size(max-content, size + 10%)'></div>",
    );
    for (name, reads) in [
      ("a", false),
      ("b", true),
      ("c", true),
      ("d", false),
      ("e", true),
      ("f", false),
      ("g", true),
      ("h", false),
      ("i", false),
      ("j", false),
      ("k", true),
      ("l", false),
      ("m", true),
      ("n", false),
      ("o", true),
      ("p", false),
      ("q", true),
      ("r", false),
      ("s", false),
      ("t", true),
      ("u", true),
    ] {
      let node = id(name);
      let flags = super::flags(
        &doc.nodes[node].tag,
        &styles.values[node],
        &styles.lengths[node],
        600.,
      );
      assert_eq!(flags & READS_BLOCK != 0, reads, "{name}");
      assert_eq!(flags & READS_VIEWPORT != 0, name == "h", "{name}");
      assert_eq!(flags & READS_EDGES != 0, "abfg".contains(name), "{name}");
    }
  }

  #[test]
  fn flags_follow_the_box_style() {
    let (doc, styles, id) = page(
      "<style>#s{box-shadow:0 0 0 900px red}#t{box-shadow:0 2px 4px red}</style>\
             <div id=a></div><div id=b style='transform:rotate(1deg)'></div>\
             <div id=c style='position:absolute'></div><div id=d style='display:none'></div>\
             <canvas id=e style='display:block'></canvas><div id=f style='container-type:inline-size'></div>\
             <div id=s></div><div id=t></div><div id=g style='position:sticky'></div>\
             <div id=h style='writing-mode:vertical-rl'></div><div id=i style='margin:0 10px 0 6px'></div>\
             <div id=j style='margin-top:4px'></div><span id=k></span><div id=l style='float:left'></div>\
             <div id=m style='position:relative;top:2px'></div><div id=n style='position:relative'></div>\
             <div id=o style='flex-grow:1'></div><div id=p style='height:50%'></div>\
             <div id=q style='height:20px'></div><div id=r style='margin:auto'></div>\
             <div id=u style='margin-bottom:2%'></div><ul><li id=v></li></ul>\
             <div id=w style='min-height:100dvh'></div><div id=x style='padding:0 .5vw;overflow:visible'></div>\
             <div id=y style='overflow:auto'></div>",
    );
    let flags = |name: &str| {
      let node = id(name);
      super::flags(
        &doc.nodes[node].tag,
        &styles.values[node],
        &styles.lengths[node],
        600.,
      )
    };
    assert_eq!(flags("w") & READS_VIEWPORT, READS_VIEWPORT);
    assert_eq!(flags("x") & READS_VIEWPORT, READS_VIEWPORT);
    assert_eq!(flags("a") & READS_VIEWPORT, 0);
    assert_eq!(flags("n") & READS_VIEWPORT, 0);
    let text = doc.nodes[id("v")]
      .parent
      .map_or(0, |list| doc.nodes[list].children[0]);
    assert_eq!(
      super::flags("#text", &styles.values[text], &styles.lengths[text], 600.) & PLAIN_BLOCK,
      0
    );
    for (name, expected) in [
      ("a", PLAIN_BLOCK),
      ("b", MOVES_CONTENT | UNCULLABLE | PLAIN_BLOCK),
      ("c", UNCULLABLE | OUT_OF_FLOW),
      ("d", OUT_OF_FLOW | HIDDEN),
      ("e", UNCULLABLE | PINNED | PLAIN_BLOCK),
      ("f", UNCULLABLE | PINNED | PLAIN_BLOCK),
      ("s", UNCULLABLE | PLAIN_BLOCK),
      ("t", PLAIN_BLOCK),
      ("g", UNCULLABLE | PINNED),
      (
        "h",
        MOVES_CONTENT | UNCULLABLE | PLAIN_BLOCK | READS_HEIGHT | READS_VIEWPORT,
      ),
      ("i", PLAIN_BLOCK),
      ("j", PLAIN_BLOCK),
      ("k", 0),
      ("l", UNCULLABLE),
      ("m", 0),
      ("n", PLAIN_BLOCK),
      ("o", 0),
      ("p", DEFINITE_SIZE | READS_HEIGHT),
      ("q", PLAIN_BLOCK | DEFINITE_SIZE),
      ("r", 0),
      ("u", PLAIN_BLOCK | READS_BLOCK),
      ("v", PLAIN_BLOCK),
    ] {
      assert_eq!(flags(name) & !READS_LAST_FRAME, expected, "{name}");
    }
    for (name, framed) in [
      ("a", false),
      ("b", false),
      ("c", false),
      ("d", false),
      ("f", false),
      ("g", false),
      ("k", false),
      ("l", false),
      ("m", false),
      ("v", false),
    ] {
      assert_eq!(flags(name) & READS_LAST_FRAME != 0, framed, "{name}");
    }
    // A list item reads only its list, so it builds again only when the list changed.
    assert!(reads_around("li", Display::ListItem, 0));
    assert!(reads_around("div", Display::TableCell, 0));
    assert!(!reads_around("q", Display::Inline, 0));
  }

  #[test]
  fn paint_only_changes_keep_the_geometry() {
    let style = |source: &str| -> css::properties::Style {
      source
        .split(';')
        .filter_map(|pair| pair.split_once(':'))
        .map(|(name, value)| (Prop::new(name), value.into()))
        .collect()
    };
    let base = style("display:flex;color:red;padding-top:4px;width:10px");
    for (other, expected) in [
      ("display:flex;color:blue;padding-top:4px;width:10px", true),
      (
        "display:flex;color:red;padding-top:4px;width:10px;background-color:#ffd;--x:1",
        true,
      ),
      (
        "display:flex;padding-top:4px;width:10px;border-top-color:red;opacity:0.5",
        true,
      ),
      (
        "display:flex;color:red;padding-top:4px;width:10px;transform:scale(2)",
        true,
      ),
      ("display:flex;color:red;padding-top:5px;width:10px", false),
      ("display:flex;color:red;padding-top:4px", false),
      (
        "display:flex;color:red;padding-top:4px;width:10px;border-top-width:1px",
        false,
      ),
      ("display:block;color:red;padding-top:4px;width:10px", false),
    ] {
      assert_eq!(cosmetic(&base, &style(other)), expected, "{other}");
      assert_eq!(cosmetic(&style(other), &base), expected, "{other}");
    }
    let (doc, ..) = page(
      "<p id=a class=x data-v=1 hidden></p><p id=b class=y data-v=2 hidden></p><p class=x></p><img src=a><img src=b>",
    );
    let shape = |index: usize| {
      content(
        doc
          .nodes
          .iter()
          .filter(|node| !node.attrs.iter().next().is_none())
          .nth(index)
          .unwrap(),
        &crate::css::properties::Style::default(),
      )
      .0
    };
    assert_eq!(shape(0), shape(1));
    assert_ne!(shape(0), shape(2));
    assert_ne!(shape(3), shape(4));
  }

  #[test]
  fn content_hash_tells_what_can_resize_a_box() {
    let style = crate::css::properties::Style::default();
    let (mut doc, ..) = page("<p class=x data-v=1 id=a>text</p>");
    let id = doc.nodes.iter().position(|node| node.tag == "p").unwrap();
    let start = content(&doc.nodes[id], &style);
    doc.nodes[id].attrs.set("class", "y");
    doc.nodes[id].attrs.set("data-v", "2");
    let cosmetic = content(&doc.nodes[id], &style);
    assert_eq!(cosmetic.0, start.0);
    assert_ne!(cosmetic.1, start.1);
    doc.nodes[id].attrs.set("colspan", "2");
    assert_ne!(content(&doc.nodes[id], &style).0, start.0);
    doc.nodes[id].attrs.remove("colspan");
    assert_eq!(content(&doc.nodes[id], &style), cosmetic);
    doc.nodes[id].value = Some("v".into());
    assert_ne!(content(&doc.nodes[id], &style).0, start.0);
    let (doc, ..) = page("<input id=f><input id=r type=range>");
    for (index, kind) in [(0, false), (1, true)] {
      let mut node = doc
        .nodes
        .iter()
        .filter(|node| node.tag == "input")
        .nth(index)
        .unwrap()
        .clone();
      let old = content(&node, &style);
      node.value = Some("5".into());
      assert_eq!(
        content(&node, &style) != old,
        kind,
        "only controls that draw their value resize with it"
      );
    }
  }

  #[test]
  fn members_are_unchanged_solid_boxes_out_of_view() {
    let zone = Zone {
      reshaped: false,
      top: 0.,
      bottom: 600.,
      clips: Vec::new(),
      resized: false,
      since: u64::MAX,
    };
    let info = Info {
      revision: 7,
      flags: PLAIN_BLOCK,
      ..Info::default()
    };
    let below = [0., 1300., 100., 20.];
    let member = |info: Info, placed: u64, bounds: [f32; 4], flex: bool| {
      super::member(
        info,
        (placed, [116., 20.], [0.; 4]),
        Some(&bounds),
        &zone,
        600.,
        flex,
      )
      .map(|(bounds, _)| bounds)
    };
    assert_eq!(member(info, 7, below, false), Some([0., 1300., 116., 20.]));
    let viewport = Info {
      revision: 7,
      flags: PLAIN_BLOCK | READS_VIEWPORT,
      ..Info::default()
    };
    assert!(member(viewport, 7, below, false).is_some());
    let resized = Zone {
      resized: true,
      ..zone.clone()
    };
    let bounds = Some(&below);
    assert!(
      super::member(
        viewport,
        (7, [116., 20.], [0.; 4]),
        bounds,
        &resized,
        600.,
        false
      )
      .is_none()
    );
    assert!(
      super::member(
        info,
        (7, [116., 20.], [0.; 4]),
        bounds,
        &resized,
        600.,
        false
      )
      .is_some()
    );
    assert_eq!(
      member(info, 7, [0., -621., 100., 20.], false),
      Some([0., -621., 116., 20.])
    );
    assert_eq!(member(info, 6, below, false), None);
    assert_eq!(member(info, 7, [0., 1100., 100., 20.], false), None);
    assert_eq!(member(info, 7, [0., -619., 100., 20.], false), None);
    assert_eq!(
      member(
        Info {
          revision: 0,
          flags: PLAIN_BLOCK,
          ..Info::default()
        },
        0,
        below,
        false
      ),
      None
    );
    assert_eq!(
      member(
        Info {
          flags: PLAIN_BLOCK | UNCULLABLE,
          ..info
        },
        7,
        below,
        false
      ),
      None
    );
    assert_eq!(member(Info { flags: 0, ..info }, 7, below, false), None);
    assert_eq!(
      member(
        Info {
          flags: PLAIN_BLOCK | DEFINITE_SIZE,
          ..info
        },
        7,
        below,
        false
      ),
      Some([0., 1300., 116., 20.])
    );
    assert_eq!(
      member(
        Info {
          flags: PLAIN_BLOCK | DEFINITE_SIZE,
          ..info
        },
        7,
        below,
        true
      ),
      None
    );
    assert_eq!(
      super::member(info, (7, [116., 20.], [0.; 4]), None, &zone, 600., false),
      None
    );
    let margins = (7, [1., 30.], [4., 3., 6., 2.]);
    for flex in [false, true] {
      assert_eq!(
        super::member(info, margins, Some(&below), &zone, 600., flex),
        Some(([0., 1300., 1., 20.], [4., 6.]))
      );
    }
    let scrolled = Zone {
      reshaped: false,
      top: 2000.,
      bottom: 2400.,
      clips: vec![3],
      resized: false,
      since: u64::MAX,
    };
    assert_eq!(
      super::member(
        info,
        (7, [1., 20.], [0.; 4]),
        Some(&below),
        &scrolled,
        600.,
        false
      ),
      Some((below.map(|v| if v == 100. { 1. } else { v }), [0.; 2]))
    );
    assert_eq!(
      super::member(
        info,
        (7, [1., 20.], [0.; 4]),
        Some(&[0., 1500., 1., 20.]),
        &scrolled,
        600.,
        false
      ),
      None
    );
  }

  #[test]
  fn runs_join_touching_members_and_size_the_spacer() {
    let bounds: HashMap<usize, [f32; 4]> = [
      (1, [0., 1000., 300., 20.]),
      (2, [0., 1024., 310., 30.]),
      (4, [0., 1058., 300., 20.]),
      (5, [0., 2000., 300., 20.]),
      (6, [0., 2024., 300., 20.]),
      (8, [0., 2048., 300., 20.]),
    ]
    .into();
    let children = [1, 2, 3, 4, 5, 6, 7, 8];
    let (slots, runs) = plan(
      &children,
      |index| children[index] != 3,
      |child| {
        bounds
          .get(&child)
          .copied()
          .filter(|_| child != 7)
          .map(|bounds| (bounds, [0.; 2], 0, None))
      },
      4.,
    );
    assert_eq!(slots, [1, 1, 0, 1, 2, 2, 0, 3]);
    let run =
      |members: Vec<usize>, tops: Vec<[f32; 2]>, top: f32, height: f32, width: f32, margins| {
        Some(Run {
          block: None,
          members,
          tops,
          top,
          height,
          width,
          contents: [0.; 10],
          margins,
          watch: Vec::new(),
          clear: 0,
        })
      };
    assert_eq!(
      runs,
      [
        run(
          vec![1, 2, 4],
          vec![[0., 20.], [24., 30.], [58., 20.]],
          1000.,
          78.,
          310.,
          [0.; 2]
        ),
        run(
          vec![5, 6],
          vec![[0., 20.], [24., 20.]],
          2000.,
          44.,
          300.,
          [0.; 2]
        ),
        run(vec![8], vec![[0., 20.]], 2048., 20., 300., [0.; 2]),
      ]
    );
    let spaced: HashMap<usize, ([f32; 4], [f32; 2])> = [
      (1, ([0., 1000., 300., 20.], [3., 5.])),
      (2, ([0., 1030., 300., 20.], [1., 2.])),
      (4, ([0., 1059., 300., 20.], [3., 5.])),
      (5, ([0., 1090., 300., 20.], [3., 5.])),
    ]
    .into();
    let (slots, runs) = plan(
      &[1, 2, 4, 5],
      |_| true,
      |child| {
        spaced
          .get(&child)
          .map(|&(bounds, margins)| (bounds, margins, 0, None))
      },
      4.,
    );
    assert_eq!(slots, [1, 1, 1, 2]);
    assert_eq!(
      runs,
      [
        run(
          vec![1, 2, 4],
          vec![[0., 20.], [30., 20.], [59., 20.]],
          1000.,
          79.,
          300.,
          [3., 5.]
        ),
        run(vec![5], vec![[0., 20.]], 1090., 20., 300., [3., 5.])
      ]
    );
    let (slots, runs) = plan(&children, |_| true, |_| None, 0.);
    assert_eq!((slots, runs), (vec![0; 8], Vec::new()));
  }

  #[test]
  fn block_runs_keep_signed_edges_across_empty_boxes() {
    use renderer::{BlockMargins, CollapsibleMarginSet};
    let edge = |a, b| CollapsibleMarginSet::from_margin(a).collapse_with_margin(b);
    let blocks = [
      (997., 0., edge(4., 0.), edge(2., -1.), true),
      (1000., 20., edge(8., -2.), edge(32., -10.), false),
      (1030., 20., edge(18., -22.), edge(5., -1.), false),
      (1054., 0., edge(2., 0.), edge(3., 0.), true),
      (1054., 10., edge(3., 0.), edge(6., 0.), false),
    ];
    let (slots, runs) = plan(
      &[0, 1, 2, 3, 4],
      |_| true,
      |i| {
        let (y, h, start, end, through) = blocks[i];
        let block = BlockMargins {
          edges: [start, end],
          through,
          scale: 1.,
        };
        Some(([0., y, 100., h], [0.; 2], 0, Some(block)))
      },
      0.,
    );
    assert_eq!(slots, [1, 2, 2, 2, 2]);
    let run = runs[1].as_ref().unwrap();
    assert_eq!(run.block.unwrap().edges, [blocks[1].2, blocks[4].3]);
    assert_eq!(run.height, 64.);
    assert_eq!(run.tops[2], [54., 0.]);
    assert!(runs[0].as_ref().unwrap().block.unwrap().through);
  }

  #[test]
  fn wrapped_lines_are_culled_whole() {
    let boxes: HashMap<usize, (bool, [f32; 4])> = [
      (1, (true, [0., 0., 100., 20.])),
      (2, (true, [104., 0., 204., 18.])),
      (3, (true, [208., 2., 308., 20.])),
      (4, (true, [0., 24., 100., 44.])),
      (5, (true, [104., 24., 204., 44.])),
      (6, (true, [208., 24., 308., 44.])),
      (7, (true, [0., 48., 100., 60.])),
      (8, (false, [104., 48., 204., 60.])),
      (9, (true, [0., 64., 300., 84.])),
      (10, (true, [0., 88., 100., 100.])),
    ]
    .into();
    let children = [1, 2, 3, 4, 5, 6, 0, 7, 8, 9, 10, 11];
    let (slots, runs) = lines(
      &children,
      |index| children[index] != 0,
      |child| boxes.get(&child).copied(),
      4.,
    );
    assert_eq!(slots, [1, 1, 1, 1, 1, 1, 0, 0, 0, 2, 0, 0]);
    let tops: Vec<_> = runs
      .iter()
      .flatten()
      .map(|run| (run.members.clone(), run.top, run.height))
      .collect();
    assert_eq!(
      tops,
      [(vec![1, 2, 3, 4, 5, 6], 0., 44.), (vec![9], 64., 20.)]
    );
    let (slots, runs) = lines(
      &[1, 2],
      |_| true,
      |child| Some((true, [0., child as f32 * 30., 0., child as f32 * 30. + 20.])),
      0.,
    );
    assert_eq!((slots, runs.len()), (vec![0, 0], 0));
  }

  #[test]
  fn shifting_moves_culled_subtrees_and_their_shadow_trees() {
    let (doc, _, id) = page(
      "<div id=a><p id=b>text</p></div><div id=c></div><div id=h></div><div id=r><i id=i></i></div>",
    );
    let text = doc.nodes[id("b")].children[0];
    let shadows = rustc_hash::FxHashMap::from_iter([(id("h"), id("r"))]);
    let mut bounds = crate::dom::LayoutMirror::default();
    for node in [id("a"), id("b"), text, id("c"), id("h"), id("i")] {
      bounds.insert(node, [1., 2., 3., 4.]);
    }
    let mut subtrees = Subtrees::default();
    for _ in 0..2 {
      shift(
        &doc,
        &shadows,
        &mut subtrees,
        &mut bounds,
        &[id("a"), id("h"), 999],
        [10., -100.],
      );
    }
    for node in [id("a"), id("b"), text, id("h"), id("i")] {
      assert_eq!(bounds.get(&node), Some(&[21., -198., 3., 4.]));
    }
    assert_eq!(bounds.get(&id("c")), Some(&[1., 2., 3., 4.]));
    assert_eq!(subtrees.1[&id("a")].len(), 3);
  }
}
