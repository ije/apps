pub(crate) mod intrinsic;
pub(crate) mod layout;
pub(crate) mod track;

use crate::css;
use crate::css::properties::Prop;
use crate::css::value::units::Lengths;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Grid {
  pub columns: Vec<f32>,
  pub rows: Vec<f32>,
  pub cells: Vec<(usize, [usize; 4], [f32; 4], bool)>,
  pub gap: [f32; 2],
  pub baseline: bool,
  pub first_item: Option<usize>,
  pub first_baseline: Option<f32>,
  // The height of the content when it is not the sum of the rows: flexible rows that sum to less than `1fr`
  // size again in the height that they first gave the grid.
  pub height: Option<f32>,
  // The heights of the captions above and below the border box of a table.
  pub captions: [f32; 2],
}

impl Grid {
  /// The size of the tracks with their gaps in an axis, or the height of the content.
  pub(crate) fn extent(&self, axis: usize) -> f32 {
    let tracks = [&self.columns, &self.rows][axis];
    self.height.filter(|_| axis == 1).unwrap_or_else(|| {
      tracks.iter().sum::<f32>() + tracks.len().saturating_sub(1) as f32 * self.gap[axis]
    })
  }

  /// The first baseline of the grid: the one that `baselines` has for its first item.
  pub(crate) fn set_first_baseline(
    &mut self,
    styles: &crate::style::ComputedStyles,
    baselines: Option<&Baselines>,
  ) {
    let Some(child) = self.first_item else {
      return;
    };
    let (Some(&[first, _]), Ok(at)) = (
      baselines.and_then(|baselines| baselines.get(&child)),
      self.cells.binary_search_by_key(&child, |cell| cell.0),
    ) else {
      return;
    };
    let (_, cell, [_, y, _, height], _) = self.cells[at];
    let area = self.columns.iter().skip(cell[0]).take(cell[2]).sum::<f32>()
      + cell[2].saturating_sub(1) as f32 * self.gap[0];
    let [top, _, bottom, _] =
      styles.lengths[child].edges(&styles.values[child], css::properties::MARGIN, area);
    self.first_baseline = Some(y + top + first.unwrap_or(height - top - bottom));
  }

  /// The width and height of the grid area of a cell placement: column, row, columns, rows.
  pub(crate) fn area(&self, place: [usize; 4]) -> [f32; 2] {
    [0, 1].map(|axis| {
      let span = place[axis + 2];
      [&self.columns, &self.rows][axis]
        .get(place[axis]..place[axis] + span)
        .map_or(0., |tracks| tracks.iter().sum())
        + self.gap[axis] * span.saturating_sub(1) as f32
    })
  }
}

// The content size of a box that skips its contents: its `contain-intrinsic-size`, or the size it remembers for
// `auto`.
pub(crate) fn intrinsic_size(
  style: &css::properties::Style,
  units: &Lengths,
  remembered: Option<[f32; 2]>,
) -> [f32; 2] {
  [0, 1].map(|axis| {
    let value = style
      .get(
        [
          Prop::CONTAIN_INTRINSIC_WIDTH,
          Prop::CONTAIN_INTRINSIC_HEIGHT,
        ][axis],
      )
      .unwrap_or("none");
    match value.strip_prefix("auto") {
      Some(length) => remembered
        .map(|size| size[axis])
        .or_else(|| units.resolve(length.trim(), 0.)),
      None => units.resolve(value, 0.),
    }
    .unwrap_or(0.)
  })
}

pub(crate) type Baselines = rustc_hash::FxHashMap<usize, [Option<f32>; 2]>;

/// With `APPS_GRID_ORACLE=1`, debug builds lay out a grid of the renderer again with the build-time layout and
/// print each item whose border box differs by more than 0.5 px: the grid, the item, the old and the new box.
#[cfg(debug_assertions)]
pub(crate) fn oracle(view: &crate::render::ViewState, id: usize, text: &renderer::TextSystem) {
  static ON: std::sync::LazyLock<bool> =
    std::sync::LazyLock::new(|| std::env::var_os("APPS_GRID_ORACLE").is_some_and(|v| v == "1"));
  if !*ON {
    return;
  }
  let mut store = view.store.borrow_mut();
  let (Some(doc), dom, _) = store.page_parts(view.id) else {
    return;
  };
  let Some(styles) = dom.styles.computed.clone() else {
    return;
  };
  let (Some(&[x, y, ..]), Some(&[width, height])) = (
    dom.geometry.mirror.get(&id),
    dom.layout.cull.widths.get(&id),
  ) else {
    return;
  };
  let (style, units) = (&styles.values[id], &styles.lengths[id]);
  let [padding, borders] = [
    units.edges(style, css::properties::PADDING, width),
    units.borders(style, width),
  ];
  let fixed = style
    .get(Prop::HEIGHT)
    .is_some_and(|v| v != "auto" && !css::value::content_size(v));
  // A subgrid takes the tracks of its area: its own with its margin, border and padding back at its ends.
  let subgrid = [Prop::GRID_TEMPLATE_COLUMNS, Prop::GRID_TEMPLATE_ROWS]
    .map(|prop| style.get(prop).is_some_and(|v| v.starts_with("subgrid")));
  let parent = std::iter::successors(doc.nodes[id].parent, |&node| doc.nodes[node].parent)
    .find(|&node| styles.values[node].get(Prop::DISPLAY) != Some("contents"));
  let inherited = (dom.layout.tracks(id).zip(parent))
    .filter(|_| subgrid.contains(&true))
    .map(|((sizes, _), parent)| {
      let margin = units.edges(style, css::properties::MARGIN, width);
      let frame = |side: usize| margin[side] + padding[side] + borders[side];
      let tracks = |axis: usize| {
        let mut tracks = sizes[axis].to_vec();
        if let (true, [first, ..]) = (subgrid[axis], &mut tracks[..]) {
          *first += frame([3, 0][axis]);
        }
        if let (true, [.., last]) = (subgrid[axis], &mut tracks[..]) {
          *last += frame([1, 2][axis]);
        }
        if subgrid[axis] { tracks } else { Vec::new() }
      };
      let (own, units) = (&styles.values[parent], &styles.lengths[parent]);
      Grid {
        columns: tracks(0),
        rows: tracks(1),
        gap: [Prop::COLUMN_GAP, Prop::ROW_GAP].map(|prop| {
          own
            .get(prop)
            .and_then(|v| units.resolve(v, width))
            .unwrap_or(0.)
        }),
        ..Default::default()
      }
    });
  let old = renderer::muted!(layout::layout(
    doc,
    id,
    &styles,
    Some(width),
    fixed.then_some(height),
    inherited.as_ref(),
    Some(&dom.layout.baselines),
    text,
    &mut dom.layout.measurements,
    true,
  ));
  let origin = [x + borders[3] + padding[3], y + borders[0] + padding[0]];
  // The mirror of a text item holds its glyphs, not its box.
  for &(child, place, [left, top, across, down], _) in &old.cells {
    let (false, Some(&[cx, cy, cw, ch])) = (
      doc
        .nodes
        .get(child)
        .is_none_or(|node| node.tag.starts_with('#')),
      dom.geometry.mirror.get(&child),
    ) else {
      continue;
    };
    let area = old.area(place)[0];
    let margin = styles.lengths[child].edges(&styles.values[child], css::properties::MARGIN, area);
    let was = [
      left + margin[3],
      top + margin[0],
      across - margin[1] - margin[3],
      down - margin[0] - margin[2],
    ];
    let now = [cx - origin[0], cy - origin[1], cw, ch];
    if was
      .iter()
      .zip(now)
      .any(|(was, now)| (was - now).abs() > 0.5)
    {
      let name = |node: usize| {
        let node = &doc.nodes[node];
        format!(
          "{}#{}",
          node.tag,
          node.attrs.get("id").map_or("", String::as_str)
        )
      };
      eprintln!(
        "GRID-ORACLE {} {}: old {was:?} new {now:?}",
        name(id),
        name(child)
      );
    }
  }
}
