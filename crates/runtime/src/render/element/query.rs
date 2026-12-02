use super::kept::Query;
use super::margin::viewport_overflow;
use crate::css;
use crate::css::properties::{Display, Overflow, Position, Prop};
use crate::{dom::Document, style::ComputedStyles};
use renderer::px;

// Like in Chrome, the viewport takes the direction of the body, or of the root when there is no body.
pub(crate) fn page_direction<'b>(doc: &Document, styles: &'b ComputedStyles) -> Option<&'b str> {
  let child = |parent: usize, tag: &str| {
    (doc.nodes[parent].children.iter().copied()).find(|&id| doc.nodes[id].tag == tag)
  };
  let html = child(0, "html")?;
  styles.values[child(html, "body").unwrap_or(html)].get(Prop::DIRECTION)
}

pub(super) fn rtl(doc: &Document, styles: &ComputedStyles, id: usize) -> bool {
  let direction = match id {
    0 => page_direction(doc, styles),
    _ => styles.values[id].get(Prop::DIRECTION),
  };
  direction == Some("rtl")
}

pub(crate) fn box_parent(doc: &Document, styles: &ComputedStyles, id: usize) -> Option<usize> {
  let mut parent = doc.nodes[id].parent;
  while let Some(ancestor) = parent
    && styles.values[ancestor].display() == Some(Display::Contents)
  {
    parent = doc.nodes[ancestor].parent;
  }
  parent
}

pub(super) fn insets(doc: &Document, styles: &ComputedStyles, node: usize, width: f32) -> [f32; 4] {
  let (style, units) = (&styles.values[node], &styles.lengths[node]);
  let (padding, borders) = (
    units.edges(style, css::properties::PADDING, width),
    units.borders(style, width),
  );
  let mut insets: [f32; 4] = std::array::from_fn(|side| padding[side] + borders[side]);
  insets[0] += crate::render::layout::size::band(doc, styles, node).unwrap_or(0.);
  insets
}

pub(super) fn unscrolled_legend(doc: &Document, styles: &ComputedStyles, id: usize) -> bool {
  doc.nodes[id].tag == "legend"
    && doc.nodes[id].parent.is_some_and(|fieldset| {
      crate::render::layout::size::band(doc, styles, fieldset).is_some()
        && crate::render::layout::size::legend(doc, styles, fieldset)
          .is_some_and(|(legend, ..)| legend == id)
    })
}

pub(super) fn href(node: &crate::dom::Node) -> Option<&str> {
  node
    .attrs
    .get("href")
    .or_else(|| node.attrs.get("xlink:href"))
    .and_then(|value| value.strip_prefix('#'))
}

// The axes, 1 for x and 2 for y, that the insets of an out-of-flow box set.
pub(super) fn inset_axes(style: &css::properties::Style) -> u8 {
  [[Prop::LEFT, Prop::RIGHT], [Prop::TOP, Prop::BOTTOM]]
    .iter()
    .enumerate()
    .filter(|(_, axis)| {
      axis
        .iter()
        .any(|&prop| style.get(prop).is_some_and(|value| value != "auto"))
    })
    .fold(0, |axes, (axis, _)| axes | 1 << axis)
}

// An empty box at the static place of an out-of-flow box, which layout moves there.
pub(super) fn static_mark(key: usize, inline: bool) -> renderer::Node {
  let mut mark = renderer::node().w(px(0.)).h(px(0.));
  mark.style().mark = Some(renderer::Mark {
    key: key as u64,
    inline,
  });
  mark
}

pub(crate) fn positioner(
  position: Position,
  mut ancestors: impl Iterator<Item = usize>,
  mut made: impl FnMut(usize) -> super::super::effects::Establishes,
) -> Option<usize> {
  let fixed = match position {
    Position::Absolute => false,
    Position::Fixed => true,
    _ => return None,
  };
  ancestors
    .find(|&ancestor| {
      let made = made(ancestor);
      if fixed { made.fixed } else { made.absolute }
    })
    .or((!fixed).then_some(0))
}

// Find the scroll container by style, not by handle, since scripts make handles for any box. `escape` is the state
// of the walk when it reaches the first ancestor, as `escape_step` gives it, or 3 to skip that ancestor.
pub(crate) fn scroller(
  doc: &Document,
  styles: &ComputedStyles,
  mut ancestors: impl Iterator<Item = usize>,
  mut escape: u8,
) -> usize {
  ancestors
    .find(|&ancestor| {
      if escape == SKIP_FIRST {
        escape = 0;
        return false;
      }
      let Some(next) = escape_step(styles, ancestor, escape) else {
        return false;
      };
      escape = next;
      ancestor != 0
        && styles.values[ancestor].overflow().into_iter().any(|axis| {
          axis.is_some_and(|value| {
            matches!(value, Overflow::Auto | Overflow::Scroll | Overflow::Hidden)
          })
        })
        && !viewport_overflow(doc, styles, ancestor)
    })
    .unwrap_or(0)
}

// Warning: this state skips the first ancestor of the walk, which must be the fieldset of a rendered legend.
pub(crate) const SKIP_FIRST: u8 = 3;

// Past an absolute (1) or fixed (2) box, only its containing block chain scrolls it. Returns `None` when the walk
// skips `node`, else the state after it.
pub(crate) fn escape_step(styles: &ComputedStyles, node: usize, escape: u8) -> Option<u8> {
  let style = &styles.values[node];
  if escape != 0 {
    let made = super::super::effects::establishes(style);
    if !(if escape == 2 {
      made.fixed
    } else {
      made.absolute
    }) {
      return None;
    }
  }
  Some(match style.position() {
    Some(Position::Absolute) => 1,
    Some(Position::Fixed) => 2,
    _ => 0,
  })
}

// A read as the parent of `id` holds it: the scroller walk of a box inside `id` goes through `id`.
pub(super) fn passed(styles: &ComputedStyles, id: usize, query: Query, below: bool) -> Query {
  match query {
    Query::Scroller(SKIP_FIRST) if below => Query::Scroller(0),
    Query::Scroller(escape) if below => {
      Query::Scroller(escape_step(styles, id, escape).unwrap_or(escape))
    }
    query => query,
  }
}

// `text-indent` as pixels and a fraction of the width of the paragraph, which the renderer resolves at layout.
pub(super) fn text_indent(
  style: &css::properties::Style,
  units: &css::value::units::Lengths,
) -> (f32, f32) {
  let Some(value) = style.get(Prop::TEXT_INDENT) else {
    return (0., 0.);
  };
  let value = value.split(" hanging").next().unwrap_or(value);
  let value = value.split(" each-line").next().unwrap_or(value);
  let pixels = units.resolve(value, 0.).unwrap_or(0.);
  match value.contains('%') {
    true => (
      pixels,
      (units.resolve(value, 100.).unwrap_or(pixels) - pixels) / 100.,
    ),
    false => (pixels, 0.),
  }
}

// Taffy applies min/max constraints through aspect ratio even with an explicit opposite size. Prevent
// max-width from changing explicit image heights.
pub(super) fn only_auto_ratio(
  mut el: renderer::Node,
  style: &css::properties::Style,
) -> renderer::Node {
  let set = |prop| style.get(prop).is_some_and(|value| value != "auto");
  let limited = |prop| style.get(prop).is_some_and(|value| value != "none");
  if set(Prop::HEIGHT) {
    if !limited(Prop::MAX_HEIGHT) {
      el = el.max_h(px(1e7));
    }
    if !set(Prop::MIN_HEIGHT) {
      el = el.min_h(px(0.));
    }
  }
  if set(Prop::WIDTH) {
    if !limited(Prop::MAX_WIDTH) {
      el = el.max_w(px(1e7));
    }
    if !set(Prop::MIN_WIDTH) {
      el = el.min_w(px(0.));
    }
  }
  el
}
