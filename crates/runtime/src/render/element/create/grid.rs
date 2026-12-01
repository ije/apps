use crate::css;
use crate::css::properties::Prop;
use crate::style::{self};
use renderer::{GridLine, Track, TrackSize, px};

// A name as a number: FNV-1a of its parts, so `a` with `-start` is the number of `a-start`.
pub(super) fn name(parts: [&str; 2]) -> u32 {
  (parts.iter().flat_map(|part| part.bytes())).fold(0x811c_9dc5u32, |hash, byte| {
    (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
  })
}

// A length of a track or gap: percentages are of the content box, which layout resolves.
pub(super) fn length(
  units: &crate::css::value::units::Lengths,
  value: &str,
  style: &mut renderer::Style,
) -> Option<renderer::Length> {
  if let Some(percent) = super::cx::percentage(value) {
    return Some(renderer::Length::Fraction(percent / 100.));
  }
  if let Some((share, offset)) = super::super::margin::percent_calc(units, value) {
    return Some(renderer::Length::Calc(share, px(offset)));
  }
  super::super::margin::percent_bound(units, value, 0., style)
    .or_else(|| units.resolve(value, 0.).map(|value| px(value).into()))
}

// The tracks and line names of `grid-template-columns` or `grid-template-rows`, after the names of the areas.
pub(super) fn tracks(
  units: &crate::css::value::units::Lengths,
  value: &str,
  style: &mut renderer::Style,
  axis: &mut renderer::GridAxis,
  repeated: bool,
) {
  let size = |value: &str, style: &mut renderer::Style| match value {
    "auto" => TrackSize::Auto,
    "min-content" => TrackSize::MinContent,
    "max-content" => TrackSize::MaxContent,
    _ => match value.strip_suffix("fr").and_then(|v| v.parse::<f32>().ok()) {
      Some(factor) => TrackSize::Fr(factor),
      None => length(units, value, style).map_or(TrackSize::Auto, TrackSize::Length),
    },
  };
  for part in css::value::tokens::components(value, ' ') {
    let (function, arguments) = part
      .strip_suffix(')')
      .and_then(|v| v.split_once('('))
      .map_or((part, Vec::new()), |(name, body)| {
        (name, css::value::tokens::components(body, ','))
      });
    let line = axis.tracks.len() as u16;
    match (function, arguments.as_slice()) {
      _ if part.starts_with('[') => axis.names.extend(
        part
          .trim_matches(['[', ']'])
          .split_whitespace()
          .map(|word| (name([word, ""]), line)),
      ),
      ("repeat", [count, body]) if !repeated => {
        let mut one = renderer::GridAxis::default();
        tracks(units, body, style, &mut one, true);
        if one.tracks.is_empty() {
          continue;
        }
        if matches!(*count, "auto-fill" | "auto-fit") {
          if axis.repeat.is_none() {
            axis.repeat = Some(Box::new(renderer::AutoRepeat {
              at: line,
              tracks: one.tracks,
              names: one.names,
              before: axis.names.len() as u16,
              fit: *count == "auto-fit",
            }));
          }
          continue;
        }
        for _ in 0..count.parse::<usize>().unwrap_or(0).min(4096) {
          if axis.tracks.len() + one.tracks.len() > 4096 {
            break;
          }
          let at = axis.tracks.len() as u16;
          axis
            .names
            .extend(one.names.iter().map(|&(name, line)| (name, at + line)));
          axis.tracks.extend_from_slice(&one.tracks);
        }
      }
      ("minmax", [min, max]) => axis.tracks.push(Track {
        min: size(min, style),
        max: size(max, style),
      }),
      ("fit-content", [limit]) => axis.tracks.push(Track {
        min: TrackSize::Auto,
        max: length(units, limit, style).map_or(TrackSize::MaxContent, TrackSize::FitContent),
      }),
      ("none" | "subgrid", _) => {}
      _ => {
        let size = size(part, style);
        axis.tracks.push(Track {
          min: size,
          max: size,
        });
      }
    }
    if axis.tracks.len() >= 4096 {
      axis.tracks.truncate(4096);
      break;
    }
  }
}

// `align-items`, `align-self`, `justify-items` and `justify-self`. `normal` is `None`, so the renderer picks.
pub(super) fn align(value: Option<&str>, justify: bool, rtl: bool) -> Option<renderer::AlignItems> {
  use renderer::AlignItems::*;
  let value = value?;
  let safe = value.starts_with("safe ");
  Some(
    match value
      .trim_start_matches("safe ")
      .trim_start_matches("unsafe ")
    {
      "stretch" => Stretch,
      "center" if safe => SafeCenter,
      "center" => Center,
      "end" | "flex-end" | "self-end" if safe => SafeFlexEnd,
      "end" | "flex-end" | "self-end" => FlexEnd,
      "start" | "flex-start" | "self-start" => FlexStart,
      "left" if justify => [FlexStart, FlexEnd][usize::from(rtl)],
      "right" if justify => [FlexEnd, FlexStart][usize::from(rtl)],
      "baseline" | "first baseline" => Baseline,
      "last baseline" => LastBaseline,
      _ => return None,
    },
  )
}

pub(super) fn block_margins(
  units: &crate::css::value::units::Lengths,
  style: &css::properties::Style,
  own: &mut renderer::Style,
) {
  for prop in [Prop::MARGIN_TOP, Prop::MARGIN_BOTTOM] {
    if let Some(value) = style.get(prop).filter(|v| v.contains('%'))
      && let Some(length) =
        length(units, value, own).filter(|v| !matches!(v, renderer::Length::Px(_)))
    {
      if prop == Prop::MARGIN_TOP {
        own.margin.top = length;
      } else {
        own.margin.bottom = length;
      }
    }
  }
}

/// Percentages of the padding and margins of a grid item are of its grid area, which layout knows, and so are the
/// ones of the padding and side margins of the boxes in it. `extra` is the padding that scroll bars add on each side.
pub(super) fn area_edges(
  units: &crate::css::value::units::Lengths,
  style: &css::properties::Style,
  own: &mut renderer::Style,
  extra: [f32; 4],
  item: bool,
) {
  for (sides, outer) in [
    (css::properties::PADDING, false),
    (css::properties::MARGIN, true),
  ] {
    for (side, prop) in sides.into_iter().enumerate() {
      let Some(value) = style
        .get(prop)
        .filter(|value| value.contains('%') && (item || !outer || side % 2 == 1))
      else {
        continue;
      };
      let pad = if outer { 0. } else { extra[side] };
      let length = match super::cx::percentage(value) {
        Some(percent) => renderer::Length::Calc(percent / 100., px(pad)),
        None => match super::super::margin::percent_calc(units, value) {
          Some((share, offset)) => renderer::Length::Calc(share, px(offset + pad)),
          None => continue,
        },
      };
      let edges = if outer {
        &mut own.margin
      } else {
        &mut own.padding
      };
      *[
        &mut edges.top,
        &mut edges.right,
        &mut edges.bottom,
        &mut edges.left,
      ][side] = length;
    }
  }
}

/// The table data of a cell or caption of a table: the nodes of its row and row group, its column and row spans,
/// and its caption flags. The rows of a table are `display: contents`, so its items are its cells.
pub(crate) fn table_cell(
  doc: &crate::dom::Document,
  styles: &style::ComputedStyles,
  id: usize,
) -> ([u32; 2], [u16; 2], u8) {
  let node = &doc.nodes[id];
  let role = style::role(styles, id);
  let key = match role {
    style::CAPTION => Some(id),
    _ => node
      .parent
      .filter(|&row| (style::ROW..=style::FOOTER).contains(&style::role(styles, row))),
  };
  let group = key.and_then(|key| doc.nodes[key].parent);
  let spans = match node.tag.as_str() {
    "td" | "th" => ["colspan", "rowspan"].map(|name| style::span(node, name) as u16),
    _ => [1; 2],
  };
  let flags = match role {
    style::CAPTION if styles.values[id].get(Prop::CAPTION_SIDE) == Some("bottom") => {
      renderer::GridItem::CAPTION | renderer::GridItem::BOTTOM
    }
    style::CAPTION => renderer::GridItem::CAPTION,
    _ => 0,
  };
  (
    [key, group].map(|node| node.map_or(0, |node| node as u32)),
    spans,
    flags,
  )
}

/// Gives an item of a grid that the renderer lays out its lines, the flags that the renderer can't see and its
/// self-alignment. An item of a table takes its table data instead of lines.
pub(super) fn grid_item(
  style: &css::properties::Style,
  rtl: bool,
  mut el: renderer::Node,
  own: u8,
  table: Option<([u32; 2], [u16; 2], u8, renderer::CellWidth)>,
) -> renderer::Node {
  let line = |value: Option<&str>, end: bool| {
    let (mut span, mut number, mut word) = (false, None, None);
    for part in value.unwrap_or("auto").split_whitespace() {
      match part.parse::<i32>() {
        Ok(value) => number = Some(value),
        _ if part == "span" => span = true,
        _ if part != "auto" => word = Some(part),
        _ => {}
      }
    }
    match (span, number, word) {
      (true, count, Some(word)) => {
        GridLine::SpanName(name([word, ""]), count.unwrap_or(1).clamp(1, 4096) as u16)
      }
      (true, count, None) => GridLine::Span(count.unwrap_or(1).clamp(1, 4096) as u16),
      (false, None, None) => GridLine::Auto,
      (false, Some(number), None) => GridLine::Line(number.clamp(-4096, 4096) as i16),
      (false, nth, Some(word)) => GridLine::Name {
        name: name([word, ""]),
        area: name([word, if end { "-end" } else { "-start" }]),
        nth: nth.unwrap_or(0).clamp(-4096, 4096) as i16,
      },
    }
  };
  let height = style.get(Prop::HEIGHT);
  let min_height = style.get(Prop::MIN_HEIGHT);
  let flags = [
    (
      min_height.is_some_and(|v| v.contains("content")),
      renderer::GridItem::CONTENT_MIN_HEIGHT,
    ),
    (
      height.is_some_and(|v| matches!(v, "stretch" | "-webkit-fill-available")),
      renderer::GridItem::STRETCH_HEIGHT,
    ),
    (
      height.is_some_and(|v| v.starts_with("calc-size(auto")),
      renderer::GridItem::AREA_HEIGHT,
    ),
  ]
  .into_iter()
  .filter(|(set, _)| *set)
  .fold(own, |flags, (_, flag)| flags | flag);
  let cell = match table {
    Some((keys, spans, own, width)) => renderer::GridCell {
      lines: spans.map(|span| [GridLine::Auto, GridLine::Span(span)]),
      flags: flags | own,
      table: keys,
      width,
      ..Default::default()
    },
    None => renderer::GridCell {
      lines: [
        [Prop::GRID_COLUMN_START, Prop::GRID_COLUMN_END],
        [Prop::GRID_ROW_START, Prop::GRID_ROW_END],
      ]
      .map(|[start, end]| [line(style.get(start), false), line(style.get(end), true)]),
      flags,
      content_height: matches!(height, Some("min-content" | "max-content" | "fit-content")),
      ..Default::default()
    },
  };
  let own = el.style();
  own.cell = (cell != renderer::GridCell::default()).then(|| std::rc::Rc::new(cell));
  own.justify_self = align(
    style.get(Prop::JUSTIFY_SELF).filter(|v| *v != "auto"),
    true,
    rtl,
  );
  own.align_self = align(
    style.get(Prop::ALIGN_SELF).filter(|v| *v != "auto"),
    false,
    rtl,
  );
  el
}
