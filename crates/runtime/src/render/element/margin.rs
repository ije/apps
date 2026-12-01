use super::super::layout::cull;
use super::Build;
use crate::css;
use crate::css::properties::{Display, Overflow, Position, Prop};
use crate::{
  dom::Document,
  style::{self, ComputedStyles},
};
use renderer::point;

/// Whether an inline box has padding, a border or a margin on a side.
pub(super) fn edge(build: &Build<'_>, id: usize, side: usize) -> bool {
  let (style, units) = (&build.styles.values[id], &build.styles.lengths[id]);
  units.edges(style, css::properties::PADDING, 0.)[side]
    + units.edges(style, css::properties::MARGIN, 0.)[side]
    + units.borders(style, 0.)[side]
    != 0.
}

/// The spliced inline boxes with a part in the run `[start, end)` of `children`, with their `CUT_*` flags.
pub(super) fn run_cuts(
  build: &Build<'_>,
  cuts: &[(usize, usize, usize)],
  children: &[usize],
  [start, end]: [usize; 2],
  in_run: impl Fn(usize) -> bool,
) -> Vec<(usize, u8)> {
  let blocky = |child: usize| {
    !in_run(child)
      && float_side(&build.styles.values[child]).is_none()
      && build.styles.values[child]
        .position()
        .is_none_or(|value| !value.is_absolute())
  };
  // An empty run is a line of its own, only for the edges of the boxes next to it.
  let edge = |cut: usize, side: usize| start < end || edge(build, cut, side);
  let mut parts = Vec::new();
  let near = cuts.partition_point(|&(_, from, _)| from <= end);
  for &(cut, from, to) in cuts[..near].iter().filter(|&&(_, _, to)| to >= start) {
    let (Some(before), Some(after)) = (
      children.get(from..start.max(from)),
      children.get(end.min(to)..to),
    ) else {
      continue;
    };
    let content = |child: &usize| in_run(*child) || blocky(*child);
    let flags = if from < end && to > start && start < end {
      (u8::from(!before.iter().any(content)) * crate::render::inline::CUT_FIRST)
        | (u8::from(!after.iter().any(content)) * crate::render::inline::CUT_LAST)
    // Like Chrome, a box that starts or ends with a block has an empty part in the line next to it.
    } else if to == start && to > from && blocky(children[to - 1]) && edge(cut, 1) {
      crate::render::inline::CUT_LAST | crate::render::inline::CUT_BEFORE
    } else if from == end && from < to && blocky(children[from]) && edge(cut, 3) {
      crate::render::inline::CUT_FIRST | crate::render::inline::CUT_AFTER
    } else {
      continue;
    };
    parts.push((cut, flags));
  }
  parts
}

pub(super) fn in_flow(doc: &Document, info: &[cull::Info], id: usize) -> bool {
  let node = &doc.nodes[id];
  !matches!(node.tag.as_str(), "#comment" | "#doctype")
    && !(node.tag == "#text" && node.text.trim_ascii().is_empty())
    && info[id].flags & cull::OUT_OF_FLOW == 0
}

/// The opacity of the inline boxes between `child` and its block `id`, which are parts of the text of the block.
pub(super) fn inline_fade(
  doc: &Document,
  styles: &style::ComputedStyles,
  child: usize,
  id: usize,
) -> f32 {
  std::iter::successors(Some(child), |&node| {
    doc.nodes.get(node).and_then(|node| node.parent)
  })
  .take_while(|&node| node != id)
  .skip(1)
  .filter(|&up| {
    !doc.nodes[up].tag.starts_with('#') && styles.values[up].display() != Some(Display::Contents)
  })
  .map(|up| super::super::effects::opacity(&styles.values[up]))
  .product()
}

pub(super) fn collapse(style: &css::properties::Style, display: Display, open: bool) -> u8 {
  use renderer::Collapse;
  if !matches!(
    display,
    Display::Block | Display::ListItem | Display::InlineBlock | Display::FlowRoot
  ) {
    return 0;
  }
  let trim = match style.get(Prop::MARGIN_TRIM) {
    Some("block") => Collapse::TRIM_START | Collapse::TRIM_END,
    Some("block-start") => Collapse::TRIM_START,
    Some("block-end") => Collapse::TRIM_END,
    _ => 0,
  };
  let edges = open
    && matches!(display, Display::Block | Display::ListItem)
    && style
      .get(Prop::CONTAINER_TYPE)
      .is_none_or(|value| value == "normal")
    && style
      .get(Prop::CONTENT_VISIBILITY)
      .is_none_or(|value| value == "visible")
    && style
      .get(Prop::ALIGN_CONTENT)
      .is_none_or(|value| value == "normal")
    && style.get(Prop::CONTAIN).is_none_or(|value| {
      !value
        .split_ascii_whitespace()
        .any(|v| matches!(v, "layout" | "paint" | "content" | "strict"))
    })
    && [Prop::COLUMN_COUNT, Prop::COLUMN_WIDTH]
      .into_iter()
      .all(|prop| style.get(prop).is_none_or(|value| value == "auto"));
  Collapse::BLOCK
    | trim
    | if edges {
      Collapse::START | Collapse::END
    } else {
      0
    }
}

// The viewport takes the overflow of the root, or of the body when the root has none.
pub(crate) fn viewport_overflow(doc: &Document, styles: &ComputedStyles, id: usize) -> bool {
  doc.nodes[id].tag == "html" && doc.nodes[id].parent == Some(0)
    || doc.nodes[id].tag == "body"
      && doc.nodes[id].parent.is_some_and(|parent| {
        doc.nodes[parent].tag == "html"
          && styles.values[parent]
            .overflow()
            .into_iter()
            .all(|axis| axis.is_none_or(|value| value == Overflow::Visible))
      })
}

// Whether the block around the line of a box has a definite height, which its percent heights resolve against.
pub(super) fn definite_line(doc: &Document, styles: &ComputedStyles, id: usize) -> Option<bool> {
  let block =
    std::iter::successors(doc.nodes[id].parent, |&node| doc.nodes[node].parent).find(|&node| {
      styles.values[node]
        .display()
        .is_some_and(|value| !matches!(value, Display::Inline | Display::Contents))
    });
  definite_height(doc, styles, block)
}

// Whether a box has a definite height: `Some(true)` when the build knows it, `Some(false)` when only layout does,
// so percentages of it must be relative lengths.
pub(super) fn definite_height(
  doc: &Document,
  styles: &ComputedStyles,
  id: Option<usize>,
) -> Option<bool> {
  let Some(id) = id else { return Some(true) };
  let (style, parent) = (&styles.values[id], doc.nodes[id].parent);
  let parent_style = |prop| parent.and_then(|parent| styles.values[parent].get(prop));
  let set = |prop| style.get(prop).is_some_and(|value| value != "auto");
  let stretched = || {
    style
      .get(Prop::ALIGN_SELF)
      .filter(|value| *value != "auto")
      .or_else(|| parent_style(Prop::ALIGN_ITEMS))
      .is_none_or(|value| matches!(value, "normal" | "stretch"))
  };
  match style.get(Prop::HEIGHT) {
    // The root element takes percentages from the viewport.
    Some(height) if height.contains('%') => match parent {
      None | Some(0) => Some(true),
      parent => definite_height(doc, styles, parent),
    },
    Some(height) if height != "auto" => styles.lengths[id].resolve(height, 0.).map(|_| true),
    _ if style.position().is_some_and(Position::is_absolute) => {
      (set(Prop::TOP) && set(Prop::BOTTOM)).then_some(true)
    }
    // A cell takes the height of its table.
    _ if style.display() == Some(Display::TableCell) => definite_height(
      doc,
      styles,
      std::iter::successors(parent, |&node| doc.nodes[node].parent)
        .find(|&node| styles.values[node].display() == Some(Display::Table)),
    ),
    // Stretched grid items, and stretched items of a flex row or growing items of a flex column of a definite
    // height.
    _ => match parent.and_then(|parent| styles.values[parent].display()) {
      // Like Chrome, a stretched grid item is definite. The renderer sizes the rows of a grid after the build, so
      // the build knows only rows of a length.
      Some(Display::Grid | Display::InlineGrid) => stretched().then(|| {
        parent.is_none_or(|grid| {
          let (style, units) = (&styles.values[grid], &styles.lengths[grid]);
          let fixed = |value: &str| {
            css::value::tokens::components(value, ' ')
              .iter()
              .all(|part| {
                part.starts_with('[')
                  || !part.contains('%')
                    && units.resolve(part, f32::NAN).is_some_and(f32::is_finite)
              })
          };
          crate::style::role(styles, grid) != 0
            || style
              .get(Prop::GRID_TEMPLATE_ROWS)
              .is_some_and(|value| value != "none" && fixed(value))
              && style.get(Prop::GRID_AUTO_ROWS).is_none_or(fixed)
            || definite_height(doc, styles, Some(grid)) == Some(true)
        })
      }),
      Some(Display::Flex | Display::InlineFlex)
        if parent_style(Prop::FLEX_DIRECTION).is_none_or(|value| value.starts_with("row")) =>
      {
        definite_height(doc, styles, parent).filter(|_| stretched())
      }
      Some(Display::Flex | Display::InlineFlex) => {
        definite_height(doc, styles, parent).filter(|_| {
          style
            .get(Prop::FLEX_GROW)
            .and_then(|value| value.parse::<f32>().ok())
            .is_some_and(|grow| grow > 0.)
        })
      }
      _ => None,
    },
  }
}

// Whether a box around this one shrinks to its content before a box of a fixed width does.
pub(super) fn shrinks_around(doc: &Document, styles: &ComputedStyles, id: usize) -> bool {
  std::iter::successors(doc.nodes[id].parent, |&node| doc.nodes[node].parent)
    .take_while(|&node| node != 0)
    .find_map(|node| {
      let style = &styles.values[node];
      let width = style.get(Prop::WIDTH).unwrap_or("auto");
      if styles.lengths[node].resolve(width, 0.).is_some() {
        return Some(false);
      }
      (float_side(style).is_some()
        || style.display().is_some_and(Display::is_inline_box)
        || style.position().is_some_and(Position::is_absolute)
        || matches!(width, "max-content" | "min-content" | "fit-content"))
      .then_some(true)
    })
    .unwrap_or(false)
}

pub(super) fn percent_calc(units: &css::value::units::Lengths, value: &str) -> Option<(f32, f32)> {
  // Bounds can look linear at the samples, so `percent_bound` takes them.
  if !value.starts_with("calc(")
    || !value.contains('%')
    || ["min(", "max(", "clamp("]
      .iter()
      .any(|name| value.contains(name))
  {
    return None;
  }
  let low = units.resolve(value, 1000.)?;
  let high = units.resolve(value, 2000.)?;
  let check = units.resolve(value, 3000.)?;
  ((check - high - (high - low)).abs() < 0.01).then(|| {
    let fraction = (high - low) / 1000.;
    (fraction, low - fraction * 1000.)
  })
}

// `min()`, `max()` and `clamp()` with percentages resolve at layout, against the real basis. The bound goes into
// `style`, which can hold 256.
pub(super) fn percent_bound(
  units: &css::value::units::Lengths,
  value: &str,
  extra: f32,
  style: &mut renderer::Style,
) -> Option<renderer::Length> {
  use renderer::Bound;
  enum Value {
    Number(f32),
    Length(Bound),
  }
  // Sums and products spread over the terms of a bound: min(a, b) + c is min(a + c, b + c).
  fn add(a: Bound, b: Bound) -> Bound {
    match (a, b) {
      (Bound::Term(s1, o1), Bound::Term(s2, o2)) => Bound::Term(s1 + s2, o1 + o2),
      (Bound::Min(all), other) | (other, Bound::Min(all)) => {
        Bound::Min(all.into_iter().map(|a| add(a, other.clone())).collect())
      }
      (Bound::Max(all), other) | (other, Bound::Max(all)) => {
        Bound::Max(all.into_iter().map(|a| add(a, other.clone())).collect())
      }
    }
  }
  fn scale(bound: Bound, by: f32) -> Bound {
    let all = |all: Vec<Bound>| all.into_iter().map(|a| scale(a, by)).collect();
    match bound {
      Bound::Term(share, offset) => Bound::Term(share * by, offset * by),
      Bound::Min(list) if by >= 0. => Bound::Min(all(list)),
      Bound::Min(list) => Bound::Max(all(list)),
      Bound::Max(list) if by >= 0. => Bound::Max(all(list)),
      Bound::Max(list) => Bound::Min(all(list)),
    }
  }
  struct Parser<'a> {
    text: &'a str,
    at: usize,
    units: &'a css::value::units::Lengths,
  }
  impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
      let rest = &self.text[self.at..];
      self.at += rest.len() - rest.trim_start().len();
      self.text.as_bytes().get(self.at).copied()
    }
    fn eat(&mut self, byte: u8) -> Option<()> {
      (self.peek()? == byte).then(|| self.at += 1)
    }
    fn sum(&mut self) -> Option<Value> {
      let mut value = self.product()?;
      loop {
        // A sign between terms has spaces around it.
        let sign = match self.peek() {
          Some(b'+') => 1.,
          Some(b'-') => -1.,
          _ => return Some(value),
        };
        if !self.text.as_bytes()[self.at - 1].is_ascii_whitespace() {
          return Some(value);
        }
        self.at += 1;
        value = match (value, self.product()?) {
          (Value::Number(a), Value::Number(b)) => Value::Number(a + sign * b),
          (Value::Length(a), Value::Length(b)) => Value::Length(add(a, scale(b, sign))),
          _ => return None,
        };
      }
    }
    fn product(&mut self) -> Option<Value> {
      let mut value = self.factor()?;
      loop {
        let divide = match self.peek() {
          Some(b'*') => false,
          Some(b'/') => true,
          _ => return Some(value),
        };
        self.at += 1;
        value = match (value, self.factor()?, divide) {
          (Value::Number(a), Value::Number(b), false) => Value::Number(a * b),
          (Value::Number(a), Value::Number(b), true) => Value::Number(a / b),
          (Value::Length(a), Value::Number(b), false)
          | (Value::Number(b), Value::Length(a), false) => Value::Length(scale(a, b)),
          (Value::Length(a), Value::Number(b), true) if b != 0. => Value::Length(scale(a, 1. / b)),
          _ => return None,
        };
      }
    }
    fn factor(&mut self) -> Option<Value> {
      if self.eat(b'(').is_some() {
        let value = self.sum()?;
        return self.eat(b')').map(|_| value);
      }
      let rest = &self.text[self.at..];
      let end = rest
        .find(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | '(' | ')' | '*' | '/'))
        .unwrap_or(rest.len());
      let token = &rest[..end];
      self.at += end;
      if self.text.as_bytes().get(self.at) != Some(&b'(') {
        if let Ok(number) = token.parse::<f32>() {
          return Some(Value::Number(number));
        }
        // A plain length or percentage, which is linear in its basis.
        let [low, high] = [1000., 2000.].map(|basis| self.units.resolve(token, basis));
        let (low, high) = (low?, high?);
        let share = (high - low) / 1000.;
        return Some(Value::Length(Bound::Term(share, low - share * 1000.)));
      }
      self.at += 1;
      let mut args = vec![self.sum()?];
      while self.eat(b',').is_some() {
        args.push(self.sum()?);
      }
      self.eat(b')')?;
      if token == "calc" && args.len() == 1 {
        return args.pop();
      }
      let mut args = args
        .into_iter()
        .map(|arg| match arg {
          Value::Length(bound) => Some(bound),
          Value::Number(_) => None,
        })
        .collect::<Option<Vec<_>>>()?;
      Some(Value::Length(match token {
        "min" => Bound::Min(args),
        "max" => Bound::Max(args),
        "clamp" if args.len() == 3 => {
          let high = args.pop()?;
          let value = args.pop()?;
          args.push(Bound::Min(vec![value, high]));
          Bound::Max(args)
        }
        _ => return None,
      }))
    }
  }
  if !value.contains('%') || !value.starts_with(['m', 'c']) {
    return None;
  }
  let index = u8::try_from(style.bounds.len()).ok()?;
  let mut parser = Parser {
    text: value,
    at: 0,
    units,
  };
  let Value::Length(bound) = parser.sum()? else {
    return None;
  };
  if parser.peek().is_some() {
    return None;
  }
  style.bounds.push(add(bound, Bound::Term(0., extra)));
  Some(renderer::Length::Bound(index))
}

pub(crate) fn overscroll(style: &css::properties::Style) -> renderer::Point<renderer::Overscroll> {
  let axis = |prop| match style.get(prop) {
    Some("contain") => renderer::Overscroll::Contain,
    Some("none") => renderer::Overscroll::None,
    _ => renderer::Overscroll::Auto,
  };
  point(
    axis(Prop::OVERSCROLL_BEHAVIOR_X),
    axis(Prop::OVERSCROLL_BEHAVIOR_Y),
  )
}

pub(super) fn clear_bits(style: &css::properties::Style) -> u8 {
  let rtl = style.get(Prop::DIRECTION) == Some("rtl");
  match style.get(Prop::CLEAR) {
    Some("left") => renderer::Flow::CLEAR_LEFT,
    Some("right") => renderer::Flow::CLEAR_RIGHT,
    Some("both") => renderer::Flow::CLEAR_LEFT | renderer::Flow::CLEAR_RIGHT,
    Some("inline-start") if rtl => renderer::Flow::CLEAR_RIGHT,
    Some("inline-start") => renderer::Flow::CLEAR_LEFT,
    Some("inline-end") if rtl => renderer::Flow::CLEAR_LEFT,
    Some("inline-end") => renderer::Flow::CLEAR_RIGHT,
    _ => 0,
  }
}

pub(super) fn float_side(style: &css::properties::Style) -> Option<bool> {
  let rtl = style.get(Prop::DIRECTION) == Some("rtl");
  match style.get(Prop::FLOAT) {
    Some("left") => Some(false),
    Some("right") => Some(true),
    Some("inline-start") => Some(rtl),
    Some("inline-end") => Some(!rtl),
    _ => None,
  }
}
