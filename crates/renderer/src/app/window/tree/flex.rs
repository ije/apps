use super::*;
use taffy::{MaybeMath, MaybeResolve, ResolveOrZero};

fn baseline_group(slot: &Slot, items: Option<AlignItems>) -> Option<AlignItems> {
  let align = slot.style.align_self.or(items)?;
  let style = slot.taffy();
  (matches!(align, AlignItems::Baseline | AlignItems::LastBaseline)
    && style.position != taffy::Position::Absolute
    && style.display != taffy::Display::None
    && !style.margin.top.is_auto()
    && !style.margin.bottom.is_auto())
  .then_some(align)
}

fn row_baseline(slot: &Slot, last: bool) -> f32 {
  let height = slot.layout.size.height;
  let base = if last {
    slot.baselines.last
  } else {
    slot.baselines.first
  }
  .unwrap_or(height);
  if slot.taffy().overflow.y.is_scroll_container() {
    base.clamp(0., height)
  } else {
    base
  }
}

fn group_extents(
  slots: &[Slot],
  line: &[usize],
  items: Option<AlignItems>,
) -> [Option<[f32; 2]>; 2] {
  let mut extents: [Option<[f32; 2]>; 2] = [None; 2];
  for &child in line {
    let slot = &slots[child];
    if let Some(group) = baseline_group(slot, items) {
      let last = group == AlignItems::LastBaseline;
      let base = row_baseline(slot, last);
      let [above, below] = extents[usize::from(last)].get_or_insert([0.; 2]);
      *above = above.max(base + slot.layout.margin.top);
      *below = below.max(slot.layout.size.height - base + slot.layout.margin.bottom);
    }
  }
  extents
}

impl LayoutTree<'_> {
  pub(super) fn flexbox(&mut self, node: NodeId, mut inputs: LayoutInput) -> LayoutOutput {
    // Like Chrome, the min-content width of a box that wraps its items is the widest min-content contribution of an
    // item, whatever their flex bases and gaps, as each item can take a line of its own.
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let style = self.slots[usize::from(node)].taffy();
    if inputs.run_mode == RunMode::ComputeSize
      && inputs.axis == taffy::RequestedAxis::Horizontal
      && inputs.known_dimensions.width.is_none()
      && inputs.available_space.width == taffy::AvailableSpace::MinContent
      && style.flex_wrap != taffy::FlexWrap::NoWrap
      && (style
        .size
        .width
        .maybe_resolve(inputs.parent_size.width, calc))
      .is_none()
    {
      let edges = (style
        .padding
        .resolve_or_zero(inputs.parent_size.width, calc)
        + style.border.resolve_or_zero(inputs.parent_size.width, calc))
      .horizontal_axis_sum();
      let [least, most] = [style.min_size.width, style.max_size.width]
        .map(|size| size.maybe_resolve(inputs.parent_size.width, calc));
      // Warning: the width of an earlier layout of this row would resolve the percent widths of its items.
      self.rows.remove(&(usize::from(node) as u32));
      let mut widest = 0f32;
      for at in 0..self.slots[usize::from(node)].children.len() {
        let child = self.slots[usize::from(node)].children[at];
        let own = self.slots[usize::from(child)].taffy();
        if own.display == taffy::Display::None || own.position == taffy::Position::Absolute {
          continue;
        }
        let margin = own.margin.resolve_or_zero(None, calc).horizontal_axis_sum();
        let [low, high] =
          [own.min_size.width, own.max_size.width].map(|size| size.maybe_resolve(None, calc));
        let width = self
          .compute_child_layout(
            child,
            super::grid::input(
              taffy::Size::NONE,
              taffy::Size::NONE,
              taffy::Size {
                width: taffy::AvailableSpace::MinContent,
                height: taffy::AvailableSpace::MaxContent,
              },
              RunMode::ComputeSize,
              taffy::RequestedAxis::Horizontal,
            ),
          )
          .size
          .width;
        widest = widest.max(width.maybe_clamp(low, high) + margin);
      }
      let width = (widest + edges).maybe_clamp(least, most).max(edges);
      return LayoutOutput::from_outer_size(taffy::Size { width, height: 0. });
    }
    // Taffy resolves percent heights of row items against a known height even when it is not definite. Such a
    // height comes from the content and limits of the box, so laying out without it gives the same size.
    if !inputs.known_dimensions_are_definite.height
      && self.slots[usize::from(node)].style.sizing.is_none()
      && self.slots[usize::from(node)].style.inline == Inline::None
      && matches!(
        self.slots[usize::from(node)].taffy().flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
      )
      && self.slots[usize::from(node)]
        .children
        .iter()
        .any(|&child| relative_height(self.slots[usize::from(child)].taffy()))
    {
      inputs.known_dimensions.height = None;
    }
    // With a definite available height, Taffy sizes an auto column from the flex bases of its items, without
    // their max heights. The height of a single-line column doesn't depend on the room, so it lays out as
    // max-content.
    let style = self.slots[usize::from(node)].taffy();
    if inputs.known_dimensions.height.is_none()
      && inputs.available_space.height.is_definite()
      && style.flex_wrap == taffy::FlexWrap::NoWrap
      && matches!(
        style.flex_direction,
        FlexDirection::Column | FlexDirection::ColumnReverse
      )
    {
      inputs.available_space.height = taffy::AvailableSpace::MaxContent;
    }
    let start = self.hung.len();
    let index = usize::from(node);
    let row = matches!(
      self.slots[index].taffy().flex_direction,
      FlexDirection::Row | FlexDirection::RowReverse
    );
    // A row without a width that overflows its room shrinks to its room, but not below its min-content width. Its
    // size comes first, so it lays out once, at the width it takes.
    let mut sized = None;
    if row
      && inputs.known_dimensions.width.is_none()
      && let taffy::AvailableSpace::Definite(available) = inputs.available_space.width
    {
      let probe = LayoutInput {
        run_mode: RunMode::ComputeSize,
        ..inputs
      };
      let size = match inputs.run_mode {
        RunMode::ComputeSize => None,
        _ => self.cache_get(node, &probe),
      }
      .unwrap_or_else(|| self.baseline_lines(node, probe, start));
      if size.size.width > available {
        let min = self.baseline_lines(
          node,
          LayoutInput {
            available_space: taffy::Size {
              width: taffy::AvailableSpace::MinContent,
              ..inputs.available_space
            },
            ..probe
          },
          start,
        );
        let width = available.max(min.size.width);
        if width < size.size.width {
          inputs.known_dimensions.width = Some(width);
        }
      }
      sized = (inputs.run_mode == RunMode::ComputeSize && inputs.known_dimensions.width.is_none())
        .then_some(size);
    }
    let mut output = match sized {
      Some(output) => output,
      None => self.baseline_lines(node, inputs, start),
    };
    if inputs.run_mode == RunMode::PerformLayout
      && matches!(
        self.slots[index].taffy().flex_direction,
        FlexDirection::Column | FlexDirection::ColumnReverse
      )
    {
      self.group_baselines(index, inputs.parent_size.width, output.size.width);
    }
    if inputs.run_mode == RunMode::PerformLayout
      && self.slots[index].style.inline == Inline::None
      && matches!(
        self.slots[index].taffy().flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
      )
    {
      self.row_baselines(index, inputs.parent_size.width, &mut output);
    }
    if inputs.run_mode != RunMode::PerformLayout || self.slots[index].style.inline != Inline::Lines
    {
      self.hung.truncate(start);
      return output;
    }
    let style = self.slots[index].style.clone();
    let lift = match style.justify_content {
      Some(AlignContent::Center) => 0.5,
      Some(AlignContent::End | AlignContent::FlexEnd) => 1.,
      _ => 0.,
    };
    let flows = |slot: &Slot| {
      slot.taffy().position != taffy::Position::Absolute
        && slot.taffy().display != taffy::Display::None
    };
    let align = |slot: &Slot| slot.style.align_self.or(style.align_items);
    let children = mem::take(&mut self.slots[index].children);
    let (mut first, mut right, mut top) = (0, f32::NEG_INFINITY, true);
    for at in 0..=children.len() {
      if let Some(&child) = children.get(at) {
        let slot = &self.slots[usize::from(child)];
        if !flows(slot) {
          continue;
        }
        let layout = &slot.layout;
        let starts = layout.location.x - layout.margin.left < right - 0.5;
        right = layout.location.x + layout.size.width + layout.margin.right;
        if !starts {
          continue;
        }
      }
      let line = &children[first..at];
      first = at;
      let (mut above, mut below) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
      for &child in line {
        let slot = &self.slots[usize::from(child)];
        if flows(slot) && align(slot) == Some(AlignItems::Baseline) {
          let layout = &slot.layout;
          let base = slot.baselines.first.unwrap_or(layout.size.height);
          above = above.max(base + layout.margin.top);
          below = below.max(layout.size.height + layout.margin.bottom - base);
        }
      }
      let mut tallest = (0., false);
      for &child in line {
        let slot = &self.slots[usize::from(child)];
        let layout = &slot.layout;
        let height = layout.size.height + layout.margin.top + layout.margin.bottom;
        let edge =
          align(slot).filter(|align| matches!(align, AlignItems::FlexStart | AlignItems::FlexEnd));
        if flows(slot) && edge.is_some() && height > tallest.0 {
          tallest = (height, edge == Some(AlignItems::FlexEnd));
        }
      }
      let drop = if tallest.1 && above.is_finite() {
        (tallest.0 - above - below).max(0.)
      } else {
        0.
      };
      // Struts after the last box take no room. A line that keeps a box through a smaller margin already
      // leaves out that much of its space, in the margin of a space of its own.
      let hang = line
        .iter()
        .rfind(|&&child| {
          let slot = &self.slots[usize::from(child)];
          flows(slot) && slot.layout.size.width > 0.
        })
        .filter(|_| lift > 0.)
        .and_then(|&end| {
          let space = hanging(self.slots, end)?;
          let layout = &self.slots[usize::from(space)].layout;
          let kept = self.hung[start..]
            .iter()
            .find(|(hung, ..)| *hung == end && space != end)
            .map_or(0., |&(_, overflow, _)| overflow);
          Some((layout.size.width + layout.margin.left + layout.margin.right - kept) * lift)
        })
        .unwrap_or(0.);
      if drop > 0. || hang > 0. {
        for &child in line {
          let slot = &mut self.slots[usize::from(child)];
          if flows(slot) {
            slot.layout.location.x += hang;
            if align(slot) == Some(AlignItems::Baseline) {
              slot.layout.location.y += drop;
            }
          }
        }
        if top {
          output.baselines.first = output.baselines.first.map(|base| base + drop);
        }
      }
      top = false;
    }
    // Taffy ignores align-content on a single line, which a button or a block still aligns in its height.
    let lift = match style.align_content {
      Some(AlignContent::Center) => 0.5,
      Some(AlignContent::End | AlignContent::FlexEnd) => 1.,
      _ => 0.,
    };
    let own = self.slots[index].taffy();
    if lift > 0. && own.flex_wrap == taffy::FlexWrap::NoWrap {
      use taffy::ResolveOrZero;
      let calc = |value, basis| crate::style::resolve_calc(value, basis);
      let width = inputs.parent_size.width;
      let edges =
        own.padding.resolve_or_zero(width, calc) + own.border.resolve_or_zero(width, calc);
      let (mut above, mut below) = (f32::INFINITY, f32::NEG_INFINITY);
      for &child in &children {
        let slot = &self.slots[usize::from(child)];
        if flows(slot) {
          let layout = &slot.layout;
          above = above.min(layout.location.y - layout.margin.top);
          below = below.max(layout.location.y + layout.size.height + layout.margin.bottom);
        }
      }
      let mut free = output.size.height - edges.top - edges.bottom - (below - above);
      if style.safe {
        free = free.max(0.);
      }
      let shift = edges.top - above + free * lift;
      if above.is_finite() && shift != 0. {
        for &child in &children {
          let slot = &mut self.slots[usize::from(child)];
          if flows(slot) {
            slot.layout.location.y += shift;
          }
        }
        let baselines = &mut output.baselines;
        for base in [&mut baselines.first, &mut baselines.last] {
          *base = base.map(|base| base + shift);
        }
      }
    }
    self.slots[index].children = children;
    self.hung.truncate(start);
    output
  }

  fn flex_lines(&self, index: usize) -> Vec<(f32, f32, Vec<usize>)> {
    let slot = &self.slots[index];
    let style = slot.taffy();
    let wraps = style.flex_wrap != taffy::FlexWrap::NoWrap;
    let row =
      (style.flex_direction == FlexDirection::Row) != (style.direction == taffy::Direction::Rtl);
    let mut lines: Vec<(f32, f32, Vec<usize>)> = Vec::new();
    let mut reached = f32::NEG_INFINITY;
    for &id in &slot.children {
      let child = usize::from(id);
      let slot = &self.slots[child];
      if slot.taffy().position == taffy::Position::Absolute
        || slot.taffy().display == taffy::Display::None
      {
        continue;
      }
      let layout = &slot.layout;
      let x = match row {
        true => layout.location.x - layout.margin.left,
        false => -layout.location.x - layout.size.width - layout.margin.right,
      };
      let top = layout.location.y - layout.margin.top;
      let bottom = layout.location.y + layout.size.height + layout.margin.bottom;
      match lines.last_mut() {
        Some(line) if !wraps || x > reached - 0.5 => {
          (line.0, line.1) = (line.0.min(top), line.1.max(bottom));
          line.2.push(child);
        }
        _ => lines.push((top, bottom, vec![child])),
      }
      reached = x + layout.size.width + layout.margin.left + layout.margin.right;
    }
    lines
  }

  fn baseline_lines(&mut self, node: NodeId, inputs: LayoutInput, start: usize) -> LayoutOutput {
    let index = usize::from(node);
    let slot = &self.slots[index];
    let items = slot.style.align_items;
    let mixed = slot.children.len() > 1
      && slot.style.inline == Inline::None
      && !(slot.taffy().flex_wrap == taffy::FlexWrap::NoWrap
        && inputs.known_dimensions.height.is_some())
      && matches!(
        slot.taffy().flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
      )
      && !(inputs.run_mode == RunMode::ComputeSize
        && inputs.axis == taffy::RequestedAxis::Horizontal)
      && {
        let mut seen = [false; 2];
        slot.children.iter().any(|&child| {
          if let Some(group) = baseline_group(&self.slots[usize::from(child)], items) {
            seen[usize::from(group == AlignItems::LastBaseline)] = true;
          }
          seen == [true; 2]
        })
      };
    if !mixed {
      return self.lines(node, inputs, start);
    }
    // Warning: Taffy shares one baseline for all items. Only the larger group's ascent and descent
    // size each line. Both groups get their own alignment in row_baselines.
    let measured = self.lines(
      node,
      LayoutInput {
        run_mode: RunMode::PerformLayout,
        ..inputs
      },
      start,
    );
    let mut overrides = rustc_hash::FxHashMap::default();
    for (_, _, line) in self.flex_lines(index) {
      let [Some(first), Some(last)] = group_extents(self.slots, &line, items) else {
        continue;
      };
      let span = |[above, below]: [f32; 2]| above + below;
      if first[0].max(last[0]) + first[1].max(last[1]) <= span(first).max(span(last)) {
        continue;
      }
      let smaller = if span(last) > span(first) {
        AlignItems::Baseline
      } else {
        AlignItems::LastBaseline
      };
      for child in line {
        let slot = &self.slots[child];
        if baseline_group(slot, items) == Some(smaller) {
          let mut style = slot.taffy().clone();
          style.align_self = Some(taffy::AlignItems::START);
          overrides.insert(child, style);
        }
      }
    }
    if overrides.is_empty() {
      return measured;
    }
    let old = mem::replace(&mut self.baseline_items, overrides);
    let output = self.lines(node, inputs, start);
    self.baseline_items = old;
    output
  }

  /// Taffy puts the items that align on their baselines at the top of their line. Like Chrome, those that align on
  /// their last baselines go to its end, and `wrap-reverse` swaps the start and the end.
  fn row_baselines(&mut self, index: usize, parent_width: Option<f32>, output: &mut LayoutOutput) {
    let style = self.slots[index].taffy();
    let reverse = style.flex_wrap == taffy::FlexWrap::WrapReverse;
    let items = self.slots[index].style.align_items;
    let kind = |slot: &Slot| baseline_group(slot, items);
    if !self.slots[index].children.iter().any(|&child| {
      match kind(&self.slots[usize::from(child)]) {
        Some(AlignItems::LastBaseline) => true,
        align => reverse && align.is_some(),
      }
    }) {
      return;
    }
    let mut lines = self.flex_lines(index);
    use taffy::ResolveOrZero;
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let edges = style.padding.resolve_or_zero(parent_width, calc)
      + style.border.resolve_or_zero(parent_width, calc);
    let wraps = style.flex_wrap != taffy::FlexWrap::NoWrap;
    let gap = style
      .gap
      .height
      .resolve_or_zero(Some(output.size.height), calc);
    let stretch = matches!(
      style.align_content.keyword,
      taffy::AlignContentKeyword::Normal | taffy::AlignContentKeyword::Stretch
    );
    // `wrap-reverse` lines go up.
    if lines.len() > 1 && lines[0].0 > lines[1].0 {
      lines.reverse();
    }
    let count = lines.len();
    for at in 0..count {
      let next = lines.get(at + 1).map(|line| line.0 - gap);
      if !wraps || stretch && at == 0 {
        lines[at].0 = edges.top;
      }
      if !wraps || stretch {
        lines[at].1 = next.unwrap_or(output.size.height - edges.bottom);
      }
    }
    // Lines that stretch share the free space. Without it, a stretched item tells no size of its line.
    let natural = |line: &[usize]| {
      let mut tallest = 0f32;
      for &child in line {
        let slot = &self.slots[child];
        if kind(slot).is_none() {
          if matches!(
            slot.style.align_self.or(items),
            None | Some(AlignItems::Stretch)
          ) && slot.taffy().size.height.is_auto()
          {
            return None;
          }
          tallest = tallest
            .max(slot.layout.size.height + slot.layout.margin.top + slot.layout.margin.bottom);
        }
      }
      Some(
        group_extents(self.slots, line, items)
          .into_iter()
          .flatten()
          .fold(tallest, |span, [a, b]| span.max(a + b)),
      )
    };
    if wraps
      && let Some(sizes) = lines
        .iter()
        .map(|(.., line)| natural(line))
        .collect::<Option<Vec<_>>>()
    {
      let inner = output.size.height - edges.top - edges.bottom;
      let used = sizes.iter().sum::<f32>() + gap * (count - 1) as f32;
      let extra = match stretch {
        true => (inner - used).max(0.) / count as f32,
        false => 0.,
      };
      let mut at = edges.top;
      for (line, size) in lines.iter_mut().zip(sizes) {
        if stretch {
          line.0 = at;
        }
        line.1 = line.0 + size + extra;
        at = line.1 + gap;
      }
    }
    for (top, bottom, line) in &lines {
      let groups = group_extents(self.slots, line, items);
      for (index, group) in [AlignItems::Baseline, AlignItems::LastBaseline]
        .into_iter()
        .enumerate()
      {
        let Some([above, below]) = groups[index] else {
          continue;
        };
        let last = index == 1;
        let shared = match last != reverse {
          true => bottom - below,
          false => top + above,
        };
        for &child in line {
          if kind(&self.slots[child]) == Some(group) {
            let slot = &self.slots[child];
            let base = row_baseline(slot, last);
            self.slots[child].layout.location.y = shared - base;
          }
        }
      }
    }
    let line = if reverse { lines.last() } else { lines.first() };
    let first = line.and_then(|(.., line)| {
      let aligned = [AlignItems::Baseline, AlignItems::LastBaseline]
        .into_iter()
        .find_map(|group| {
          let mut line = line.iter().copied();
          line.find(|&child| kind(&self.slots[child]) == Some(group))
        });
      let slot = &self.slots[aligned.or(line.first().copied())?];
      let base = match kind(slot) {
        Some(AlignItems::LastBaseline) => slot.baselines.last,
        _ => slot.baselines.first,
      };
      Some(slot.layout.location.y + base?)
    });
    output.baselines.first = first.or(output.baselines.first);
  }
}
