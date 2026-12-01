use super::*;

impl LayoutTree<'_> {
  // Preserve Taffy's sum order for exact layout values. Fall back to Taffy for unsupported rows.
  pub(super) fn row(&mut self, node: NodeId, inputs: LayoutInput) -> Option<LayoutOutput> {
    use taffy::{AlignContentKeyword, CompactLength, MaybeMath, MaybeResolve, ResolveOrZero};
    let LayoutInput {
      known_dimensions: known,
      parent_size,
      available_space,
      run_mode,
      sizing_mode,
      ..
    } = inputs;
    let width = known.width?;
    let index = usize::from(node);
    let style = self.slots[index].taffy();
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let aligns = |align: taffy::AlignItems| {
      align.safety == taffy::AlignmentSafety::Default
        && matches!(
          align.keyword,
          AlignItemsKeyword::Normal
            | AlignItemsKeyword::Stretch
            | AlignItemsKeyword::Center
            | AlignItemsKeyword::FlexStart
            | AlignItemsKeyword::Start
        )
    };
    if self.exact
      || run_mode != RunMode::PerformLayout
      || !inputs.known_dimensions_are_definite.width
      || style.flex_direction != FlexDirection::Row
      || style.flex_wrap != taffy::FlexWrap::NoWrap
      || style.direction != taffy::Direction::Ltr
      || style.box_sizing != taffy::BoxSizing::BorderBox
      || style.aspect_ratio.is_some()
      || !aligns(style.align_items)
      || !matches!(
        style.justify_content.keyword(),
        AlignContentKeyword::Normal | AlignContentKeyword::Start | AlignContentKeyword::FlexStart
      )
      || !matches!(
        style.align_content.keyword,
        AlignContentKeyword::Normal
          | AlignContentKeyword::Stretch
          | AlignContentKeyword::Start
          | AlignContentKeyword::FlexStart
      )
      || style.gap.width.into_raw().tag() != CompactLength::LENGTH_TAG
      || self.slots[index].style.inline == Inline::Lines
    {
      return None;
    }
    let simple = self.slots[index].children.iter().all(|&child| {
      let slot = &self.slots[usize::from(child)];
      let child = slot.taffy();
      child.display == taffy::Display::None
        || child.position != taffy::Position::Absolute
          && !table(slot)
          && aligns(child.align_self.unwrap_or(style.align_items))
          && !child.flex_basis.is_sizing_keyword()
          && !child.flex_basis.is_content()
          && plain(child)
    });
    if !simple {
      return None;
    }
    let padding = style.padding.resolve_or_zero(parent_size.width, calc);
    let border = style.border.resolve_or_zero(parent_size.width, calc);
    let inset = padding + border;
    let min = style.min_size.maybe_resolve(parent_size, calc);
    let max = style.max_size.maybe_resolve(parent_size, calc);
    let definite = match (min.height, max.height) {
      (Some(min), Some(max)) if max <= min => Some(min),
      _ => None,
    };
    let styled = match sizing_mode {
      taffy::SizingMode::InherentSize => style
        .size
        .height
        .maybe_resolve(parent_size.height, calc)
        .maybe_clamp(min.height, max.height),
      taffy::SizingMode::ContentSize => None,
    };
    let pb = padding.sum_axes() + border.sum_axes();
    let fixed = known.height.or(definite.or(styled).maybe_max(pb.height));
    let (main, cross) = (inset.left + inset.right, inset.top + inset.bottom);
    let inner = (width - main, fixed.map(|height| height - cross));
    let gap = style.gap.width.into_raw().value();
    let (align_items, contain) = (style.align_items, style.contain);
    let space = match fixed {
      Some(height) => taffy::AvailableSpace::Definite((height - cross).max(0.)),
      None => available_space.height.maybe_sub(cross).maybe_max(0.),
    };
    struct Item {
      node: NodeId,
      order: u32,
      margin: taffy::Rect<f32>,
      padding: taffy::Rect<f32>,
      border: taffy::Rect<f32>,
      stretch: bool,
      center: bool,
      cross: Option<f32>,
      sides: f32,
      scrolls: bool,
      grow: f32,
      basis: f32,
      floor: f32,
      limit: Option<f32>,
      hypothetical: f32,
      target: f32,
      frozen: bool,
      violation: f32,
    }
    let mut items = Vec::with_capacity(self.slots[index].children.len());
    for order in 0..self.slots[index].children.len() {
      let child = self.slots[index].children[order];
      let style = self.slots[usize::from(child)].taffy();
      if style.display == taffy::Display::None {
        continue;
      }
      let margin = style.margin.resolve_or_zero(Some(inner.0), calc);
      let padding = style.padding.resolve_or_zero(Some(inner.0), calc);
      let border = style.border.resolve_or_zero(Some(inner.0), calc);
      let percents = taffy::Size {
        width: Some(inner.0),
        height: inner.1,
      };
      let size = style.size.maybe_resolve(percents, calc);
      let [min, max] =
        [style.min_size, style.max_size].map(|size| size.maybe_resolve(percents, calc));
      let align = style.align_self.unwrap_or(align_items).keyword;
      let stretch = matches!(
        align,
        AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
      ) && style.size.height.is_auto();
      if stretch && inner.1.is_none() {
        return None;
      }
      let automatic = min
        .width
        .or(style.overflow.x.is_scroll_container().then_some(0.));
      let basis = style.flex_basis.maybe_resolve(Some(inner.0), calc);
      let (grow, shrink, auto) = (
        style.flex_grow,
        style.flex_shrink,
        style.flex_basis.is_auto(),
      );
      let scrolls = style.overflow.y.is_scroll_container();
      let edges = padding + border;
      let lines = taffy::Size {
        width: (padding.left + padding.right) + (border.left + border.right),
        height: edges.top + edges.bottom,
      };
      let spaced = match space {
        taffy::AvailableSpace::Definite(value) => taffy::AvailableSpace::Definite(
          (inner.1.unwrap_or(value) - (margin.top + margin.bottom)).max(0.),
        ),
        other => other,
      };
      let known = taffy::Size {
        width: None,
        height: size
          .height
          .or(stretch.then(|| spaced.into_option()).flatten()),
      };
      let measure = |tree: &mut Self, width: taffy::AvailableSpace| {
        tree
          .compute(
            child,
            LayoutInput {
              run_mode: RunMode::ComputeSize,
              sizing_mode: taffy::SizingMode::ContentSize,
              axis: taffy::RequestedAxis::Horizontal,
              known_dimensions: known,
              known_dimensions_are_definite: taffy::Size {
                width: true,
                height: true,
              },
              parent_size: taffy::Size {
                width: None,
                height: inner.1,
              },
              available_space: taffy::Size {
                width,
                height: spaced,
              },
              vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
            None,
          )
          .size
          .width
      };
      let (basis, set) = match (basis, size.width) {
        (Some(basis), _) => (basis, true),
        (None, Some(width)) if auto => (width, false),
        _ => (measure(self, taffy::AvailableSpace::MaxContent), false),
      };
      let basis = basis.max(lines.width);
      let floor = match automatic {
        Some(floor) => floor,
        None if set => measure(self, taffy::AvailableSpace::MinContent)
          .maybe_min(size.width)
          .maybe_min(max.width)
          .maybe_max(Some(edges.left + edges.right)),
        None => 0.,
      };
      let lowest = floor
        .maybe_max(min.width)
        .maybe_max(Some(edges.left + edges.right));
      let hypothetical = basis.maybe_clamp(Some(lowest), max.width);
      items.push(Item {
        node: child,
        order: order as u32,
        margin,
        padding,
        border,
        stretch,
        center: align == AlignItemsKeyword::Center,
        cross: size.height.map(|height| height.max(lines.height)),
        sides: lines.height,
        scrolls,
        grow,
        basis,
        floor,
        limit: max.width,
        hypothetical,
        target: hypothetical,
        frozen: grow == 0. && shrink == 0.,
        violation: 0.,
      });
    }
    let gaps = if items.len() <= 1 {
      0.
    } else {
      gap * (items.len() - 1) as f32
    };
    let used = gaps
      + items
        .iter()
        .map(|item| item.hypothetical + (item.margin.left + item.margin.right))
        .sum::<f32>();
    if used > inner.0 {
      return None;
    }
    if used < inner.0 {
      for item in &mut items {
        item.frozen |= item.basis > item.hypothetical;
      }
      let taken = |items: &[Item]| {
        gaps
          + items
            .iter()
            .map(|item| match item.frozen {
              true => item.target + (item.margin.left + item.margin.right),
              false => item.basis + (item.margin.left + item.margin.right),
            })
            .sum::<f32>()
      };
      let initial = inner.0 - taken(&items);
      while !items.iter().all(|item| item.frozen) {
        let used = taken(&items);
        let grows = items
          .iter()
          .filter(|item| !item.frozen)
          .fold(0., |sum, item| sum + item.grow);
        let free = match grows < 1. {
          true => (initial * grows - gaps).min(inner.0 - used),
          false => inner.0 - used,
        };
        if free.is_normal() && grows > 0. {
          for item in items.iter_mut().filter(|item| !item.frozen) {
            item.target = item.basis + free * (item.grow / grows);
          }
        }
        let mut total = 0.;
        for item in items.iter_mut().filter(|item| !item.frozen) {
          let clamped = item
            .target
            .maybe_clamp(Some(item.floor), item.limit)
            .max(0.);
          item.violation = clamped - item.target;
          item.target = clamped;
          total += item.violation;
        }
        for item in items.iter_mut().filter(|item| !item.frozen) {
          item.frozen = match total {
            total if total > 0. => item.violation > 0.,
            total if total < 0. => item.violation < 0.,
            _ => true,
          };
        }
      }
    }
    let outer = inner.0 + main;
    let parent = taffy::Size {
      width: Some(inner.0),
      height: inner.1,
    };
    let stretched =
      fixed.map(|height| (height.maybe_clamp(min.height, max.height) - cross).max(0.));
    let mut outputs = Vec::with_capacity(items.len());
    for item in &items {
      let margins = item.margin.top + item.margin.bottom;
      let available = space
        .map_definite_value(|value| (value - margins).max(0.))
        .maybe_max(item.sides);
      let height = match (item.stretch, item.cross) {
        (true, _) => stretched.map(|line| (line - margins).max(0.)),
        (false, height) => height,
      };
      let output = self.compute(
        item.node,
        LayoutInput {
          run_mode: RunMode::PerformLayout,
          sizing_mode: taffy::SizingMode::ContentSize,
          axis: taffy::RequestedAxis::Both,
          known_dimensions: taffy::Size {
            width: Some(item.target),
            height,
          },
          known_dimensions_are_definite: taffy::Size {
            width: true,
            height: height.is_some(),
          },
          parent_size: parent,
          available_space: taffy::Size {
            width: taffy::AvailableSpace::Definite(
              (outer - (item.margin.left + item.margin.right)).max(0.),
            ),
            height: available,
          },
          vertical_margins_are_collapsible: taffy::Line::FALSE,
        },
        None,
      );
      if output.size.height.max(item.sides) != output.size.height {
        return None;
      }
      outputs.push(output);
    }
    let line = match stretched {
      Some(line) => line,
      None => items
        .iter()
        .zip(&outputs)
        .map(|(item, output)| output.size.height + (item.margin.top + item.margin.bottom))
        .fold(0., f32::max)
        .maybe_clamp(min.height.maybe_sub(cross), max.height.maybe_sub(cross)),
    };
    let height = fixed
      .unwrap_or(line + 0. + cross)
      .maybe_clamp(min.height, max.height)
      .max(cross);
    let (mut total, mut first) = (inset.left, None);
    for (number, (item, output)) in items.iter().zip(&outputs).enumerate() {
      let offset = if number == 0 { 0. } else { gap };
      let free = line - (output.size.height + (item.margin.top + item.margin.bottom));
      let top = inset.top + if item.center { free / 2. } else { 0. } + item.margin.top;
      let mut layout = Layout::with_order(item.order);
      layout.size = output.size;
      layout.location = taffy::Point {
        x: total + offset + item.margin.left,
        y: top,
      };
      layout.padding = item.padding;
      layout.border = item.border;
      layout.margin = item.margin;
      self.set_unrounded_layout(item.node, &layout);
      if number == 0 {
        let baseline = output.baselines.first.unwrap_or(output.size.height);
        first = Some(
          top
            + if item.scrolls {
              baseline.min(output.size.height).max(0.)
            } else {
              baseline
            },
        );
      }
      total += offset + (item.margin.left + item.margin.right) + output.size.width;
    }
    let size = taffy::Size {
      width: outer,
      height,
    };
    for order in 0..self.slots[index].children.len() {
      let child = self.slots[index].children[order];
      if self.slots[usize::from(child)].taffy().display == taffy::Display::None {
        self.hide(child, order);
      }
    }
    Some(finish(size, border, contain, first))
  }

  // Preserve Taffy's sum order. Columns that can flex, shrink or move items must use Taffy.
  pub(super) fn stack(&mut self, node: NodeId, inputs: LayoutInput) -> Option<LayoutOutput> {
    use taffy::{AlignContentKeyword, CompactLength, MaybeMath, MaybeResolve, ResolveOrZero};
    let LayoutInput {
      known_dimensions: known,
      parent_size,
      available_space,
      run_mode,
      sizing_mode,
      axis,
      ..
    } = inputs;
    let joined = mem::take(&mut self.joined);
    let index = usize::from(node);
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    if self.slots[index].floats
      && run_mode == RunMode::ComputeSize
      && axis == taffy::RequestedAxis::Both
      && known.width.is_none()
      && sizing_mode == taffy::SizingMode::ContentSize
      && self.slots[index].taffy().flex_direction == FlexDirection::Column
      && self.slots[index].style.inline != Inline::Lines
    {
      let mut probe = |width| {
        let probe = LayoutInput {
          axis: taffy::RequestedAxis::Horizontal,
          available_space: taffy::Size {
            width,
            ..available_space
          },
          ..inputs
        };
        self.compute(node, probe, None).size.width
      };
      let mut width = probe(taffy::AvailableSpace::MaxContent);
      if let taffy::AvailableSpace::Definite(room) = available_space.width {
        width = width
          .min(room)
          .max(probe(taffy::AvailableSpace::MinContent));
      }
      let style = self.slots[index].taffy();
      let [min, max] = [style.min_size.width, style.max_size.width]
        .map(|size| size.maybe_resolve(parent_size.width, calc));
      let sized = LayoutInput {
        known_dimensions: taffy::Size {
          width: Some(width.maybe_clamp(min, max)),
          ..known
        },
        ..inputs
      };
      return Some(self.compute(node, sized, None));
    }
    // Warning: Taffy measures the width of each item with its height as known, so a plain column has no height that
    // can be known or flexed, and no item takes its width from its height: by a ratio, or as a wrapping column flex
    // or a column-flow grid, whose columns come from that height.
    let column = || {
      let style = self.slots[index].taffy();
      let unknown = |size: taffy::Dimension| size.maybe_resolve(parent_size.height, calc).is_none();
      !self.exact
        && !matches!(available_space.width, taffy::AvailableSpace::Definite(_))
        && known.height.is_none()
        && (sizing_mode == taffy::SizingMode::ContentSize || unknown(style.size.height))
        && unknown(style.min_size.height.into())
        && unknown(style.max_size.height.into())
        && style.aspect_ratio.is_none()
        && style.min_size.width.is_auto()
        && style.max_size.width.is_auto()
        && style.flex_wrap == taffy::FlexWrap::NoWrap
        && self.slots[index].children.iter().all(|&child| {
          let slot = &self.slots[usize::from(child)];
          let child = slot.taffy();
          child.position == taffy::Position::Absolute
            || child.display == taffy::Display::None
            || child.flex_basis.is_auto()
              && child.aspect_ratio.is_none()
              && !(slot.style.display == Display::Flex
                && matches!(
                  child.flex_direction,
                  FlexDirection::Column | FlexDirection::ColumnReverse
                )
                && child.flex_wrap != taffy::FlexWrap::NoWrap)
              && !(slot.style.display == Display::Grid
                && slot
                  .style
                  .grid
                  .as_ref()
                  .is_some_and(|grid| grid.column_flow))
        })
    };
    if run_mode == RunMode::ComputeSize
      && axis == taffy::RequestedAxis::Horizontal
      && known.width.is_none()
      && (sizing_mode == taffy::SizingMode::ContentSize
        || (self.slots[index].taffy().size.width)
          .maybe_resolve(parent_size.width, calc)
          .is_none())
      && self.slots[index].taffy().flex_direction == FlexDirection::Column
      && self.slots[index].style.inline != Inline::Lines
      && (self.slots[index].floats || column())
    {
      use taffy::ResolveOrZero;
      let style = self.slots[index].taffy();
      let sides = (style.padding.resolve_or_zero(parent_size.width, calc)
        + style.border.resolve_or_zero(parent_size.width, calc))
      .horizontal_axis_sum();
      let most = available_space.width != taffy::AvailableSpace::MinContent;
      let (mut widest, mut run) = (0f32, [0f32; 2]);
      for order in 0..self.slots[index].children.len() {
        let child = self.slots[index].children[order];
        let slot = &self.slots[usize::from(child)];
        let (bits, style) = (slot.style.flow, slot.taffy());
        if style.display == taffy::Display::None || style.position == taffy::Position::Absolute {
          continue;
        }
        // Warning: a line box and a block are both `Flow::BLOCK`, and only a block is a block container.
        let adds = bits & Flow::BLOCK == 0 || !slot.style.block;
        let margin = style
          .margin
          .resolve_or_zero(None, calc)
          .horizontal_axis_sum();
        let probe = LayoutInput {
          known_dimensions: taffy::Size::NONE,
          parent_size: taffy::Size::NONE,
          available_space: taffy::Size {
            width: available_space.width,
            height: taffy::AvailableSpace::MaxContent,
          },
          sizing_mode: taffy::SizingMode::InherentSize,
          ..inputs
        };
        let size = self.compute(child, probe, None).size.width + margin;
        if bits & Flow::CLEAR_LEFT != 0 {
          run[0] = 0.;
        }
        if bits & Flow::CLEAR_RIGHT != 0 {
          run[1] = 0.;
        }
        if most && bits & Flow::FLOAT != 0 {
          run[usize::from(bits & Flow::RIGHT != 0)] += size.max(0.);
          widest = widest.max(run[0] + run[1]);
        } else {
          widest = widest.max(size + if most && adds { run[0] + run[1] } else { 0. });
          run = [0.; 2];
        }
      }
      return Some(LayoutOutput::from_outer_size(taffy::Size {
        width: widest + sides,
        height: 0.,
      }));
    }
    let width = known.width?;
    let style = self.slots[index].taffy();
    // Floats lay out the same way in both passes, so the debug check compares only cached results.
    let floating = joined || self.slots[index].floats;
    let starts = |align: Option<taffy::AlignItems>| {
      align.is_none_or(|align| {
        matches!(
          align.keyword,
          AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
        )
      })
    };
    // A box with floats must not fall back to flexbox, which stacks them as blocks.
    if style.flex_direction != FlexDirection::Column
      || style.flex_wrap != taffy::FlexWrap::NoWrap
      || style.gap.height.into_raw().tag() != CompactLength::LENGTH_TAG
      || self.slots[index].style.inline == Inline::Lines
      || !floating
        && (self.exact
          || style.direction != taffy::Direction::Ltr
          || style.box_sizing != taffy::BoxSizing::BorderBox
          || style.aspect_ratio.is_some()
          || (self.slots[index].style.sizing.as_ref()).is_some_and(|sizing| sizing.ratio.is_some())
          || !starts(Some(style.align_items)))
    {
      return None;
    }
    let flow = |child: &taffy::Style| {
      child.position != taffy::Position::Absolute && child.display != taffy::Display::None
    };
    let content =
      |slot: &Slot| (slot.style.sizing.as_ref()).is_some_and(|sizing| sizing.width.is_some());
    let simple = self.slots[index].children.iter().all(|&child| {
      let slot = &self.slots[usize::from(child)];
      let floated = slot.style.flow & Flow::FLOAT != 0;
      let child = slot.taffy();
      match child.position {
        _ if floating && child.position != taffy::Position::Absolute => {
          floated || child.box_sizing == taffy::BoxSizing::BorderBox || slot.style.sizing.is_some()
        }
        _ if child.display == taffy::Display::None => true,
        taffy::Position::Absolute => {
          let align = child.align_self.unwrap_or(style.align_items);
          align.safety == taffy::AlignmentSafety::Default
            && matches!(
              align.keyword,
              AlignItemsKeyword::Normal
                | AlignItemsKeyword::Stretch
                | AlignItemsKeyword::FlexStart
                | AlignItemsKeyword::Start
            )
            && matches!(
              style.justify_content.keyword(),
              AlignContentKeyword::Normal
                | AlignContentKeyword::Start
                | AlignContentKeyword::FlexStart
                | AlignContentKeyword::Stretch
                | AlignContentKeyword::SpaceBetween
            )
        }
        _ if table(slot) || content(slot) => {
          (starts(child.align_self)
            || child.align_self.is_some_and(|align| {
              matches!(
                align.keyword,
                AlignItemsKeyword::FlexStart | AlignItemsKeyword::Start
              )
            }))
            && child.flex_basis.is_auto()
            && plain(child)
            && (!table(slot)
              || (slot.style.grid.as_deref())
                .and_then(|grid| grid.table.as_deref())
                .is_some_and(|table| {
                  matches!(table.height, crate::Length::Auto | crate::Length::Px(_))
                }))
        }
        _ => starts(child.align_self) && child.flex_basis.is_auto() && plain(child),
      }
    });
    if !simple {
      return None;
    }
    let padding = style.padding.resolve_or_zero(parent_size.width, calc);
    let border = style.border.resolve_or_zero(parent_size.width, calc);
    let inset = padding + border;
    let adjust = super::adjust(style, parent_size.width);
    let min = style
      .min_size
      .maybe_resolve(parent_size, calc)
      .maybe_add(adjust);
    let max = style
      .max_size
      .maybe_resolve(parent_size, calc)
      .maybe_add(adjust);
    let pb = padding.top + padding.bottom + (border.top + border.bottom);
    let definite = match (min.height, max.height) {
      (Some(min), Some(max)) if max <= min => Some(min),
      _ => None,
    };
    let styled = match sizing_mode {
      taffy::SizingMode::InherentSize => style
        .size
        .height
        .maybe_resolve(parent_size.height, calc)
        .maybe_add(adjust.height)
        .maybe_clamp(min.height, max.height),
      taffy::SizingMode::ContentSize => None,
    };
    let ratio = style
      .aspect_ratio
      .filter(|_| floating && styled.is_none())
      .map(|ratio| (width - adjust.width) / ratio + adjust.height);
    let fixed = known.height.or(definite.or(styled).or(ratio).maybe_max(pb));
    let main = inset.top + inset.bottom;
    let cross = inset.left + inset.right;
    // The items of a flex column with a fixed height get definite heights, which this path doesn't give, so
    // percent heights in them need flexbox.
    if run_mode == RunMode::ComputeSize
      && (fixed.is_some() && !floating || axis == taffy::RequestedAxis::Horizontal)
      || width.maybe_clamp(min.width, max.width) != width && !floating
      || fixed.is_some()
        && !floating
        && !self.slots[index].style.block
        && self.slots[index].children.iter().any(|&child| {
          (self.slots[usize::from(child)].children.iter())
            .any(|&kid| relative_height(self.slots[usize::from(kid)].taffy()))
        })
    {
      return None;
    }
    let width = width.maybe_clamp(min.width, max.width);
    // A box beside floats is in the formatting context of its parent, and other boxes with floats make one.
    let context = (floating && !joined).then(|| {
      let outer = (
        mem::take(&mut self.floats),
        self.origin,
        self.ceiling,
        self.reach,
      );
      (self.ceiling, self.reach) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
      outer
    });
    let origin = if joined { self.origin } else { [0.; 2] };
    let edges = [origin[0] + inset.left, origin[0] + width - inset.right];
    let inner = width - cross;
    let line = (width - cross).max(0.);
    let gap = style.gap.height.into_raw().value();
    let (justify, contain, aligned) = (
      style.justify_content.keyword(),
      style.contain,
      style.align_items,
    );
    let perform = run_mode == RunMode::PerformLayout;
    let mut total = inset.top;
    let (mut items, mut hypothetical, mut contents, mut grows, mut shrinks) =
      (0, 0., 0., false, false);
    let mut first = None;
    // `plain` keeps percent heights out of the other columns.
    let tall = fixed
      .filter(|_| floating)
      .map(|height| (height - main).max(0.));
    // The offsets of a relatively positioned box.
    let shift = |offsets: taffy::Rect<taffy::LengthPercentageAuto>| {
      let side = |start: taffy::LengthPercentageAuto, end: taffy::LengthPercentageAuto, basis| {
        let start: Option<f32> = start.maybe_resolve(basis, calc);
        let end: Option<f32> = end.maybe_resolve(basis, calc);
        start.or(end.map(|end| -end)).unwrap_or(0.)
      };
      [
        side(offsets.left, offsets.right, Some(inner)),
        side(offsets.top, offsets.bottom, tall),
      ]
    };
    for order in 0..self.slots[index].children.len() {
      let child = self.slots[index].children[order];
      let style = self.slots[usize::from(child)].taffy();
      if !flow(style) {
        continue;
      }
      let mut margin = style.margin.resolve_or_zero(Some(inner), calc);
      let (offsets, sized_by, self_align) = (style.inset, style.size.width, style.align_self);
      let [auto_left, auto_right] = [style.margin.left.is_auto(), style.margin.right.is_auto()];
      let padding = style.padding.resolve_or_zero(Some(inner), calc);
      let border = style.border.resolve_or_zero(Some(inner), calc);
      let sides = (padding + border).sum_axes();
      let adjust = match style.box_sizing {
        taffy::BoxSizing::ContentBox => sides.width,
        taffy::BoxSizing::BorderBox => 0.,
      };
      let resolve =
        |size: taffy::Dimension| size.maybe_resolve(Some(inner), calc).maybe_add(adjust);
      let [min, max] = [style.min_size, style.max_size].map(|size| resolve(size.width.into()));
      let width = match resolve(style.size.width) {
        None => (line - (margin.left + margin.right))
          .max(0.)
          .maybe_clamp(min, max)
          .max(sides.width),
        Some(width) => width.maybe_clamp(min, max).max(sides.width),
      };
      let (grow, shrink, styled) = (
        style.flex_grow,
        style.flex_shrink,
        style.size.height.into_raw(),
      );
      let input = |run_mode, axis, width: Option<f32>, space| LayoutInput {
        run_mode,
        sizing_mode: taffy::SizingMode::InherentSize,
        axis,
        known_dimensions: taffy::Size {
          width,
          height: None,
        },
        known_dimensions_are_definite: taffy::Size {
          width: true,
          height: true,
        },
        parent_size: taffy::Size {
          width: Some(inner),
          height: tall,
        },
        available_space: taffy::Size {
          width: space,
          height: taffy::AvailableSpace::MaxContent,
        },
        vertical_margins_are_collapsible: taffy::Line::FALSE,
      };
      let (run, requested) = if perform {
        (RunMode::PerformLayout, taffy::RequestedAxis::Both)
      } else {
        (RunMode::ComputeSize, taffy::RequestedAxis::Vertical)
      };
      let sized = |width: f32| {
        input(
          run,
          requested,
          Some(width),
          taffy::AvailableSpace::Definite(width),
        )
      };
      let bits = if floating {
        self.slots[usize::from(child)].style.flow
      } else {
        0
      };
      if bits & Flow::FLOAT != 0 {
        let width = match resolve(style.size.width) {
          Some(width) => width.maybe_clamp(min, max).max(sides.width),
          None => {
            let mut probe = |space| {
              let probe = input(
                RunMode::ComputeSize,
                taffy::RequestedAxis::Horizontal,
                None,
                space,
              );
              self.compute(child, probe, None).size.width
            };
            let low = probe(taffy::AvailableSpace::MinContent);
            let high = probe(taffy::AvailableSpace::MaxContent);
            high
              .min(line - margin.left - margin.right)
              .max(low)
              .maybe_clamp(min, max)
              .max(sides.width)
          }
        };
        // A full layout also when the parent only measures, since some boxes measure to another height
        // than they lay out, and the floats of both passes must be the same.
        let output = self.compute(
          child,
          input(
            RunMode::PerformLayout,
            taffy::RequestedAxis::Both,
            Some(width),
            taffy::AvailableSpace::Definite(width),
          ),
          None,
        );
        let size = [
          width + margin.left + margin.right,
          output.size.height + margin.top + margin.bottom,
        ];
        let [x, y] = self.place(edges, size, origin[1] + total, bits, child);
        if perform {
          let mut layout = Layout::with_order(order as u32);
          layout.size = taffy::Size {
            width,
            height: output.size.height,
          };
          let [right, down] = shift(offsets);
          layout.location = taffy::Point {
            x: x - origin[0] + margin.left + right,
            y: y - origin[1] + margin.top + down,
          };
          layout.padding = padding;
          layout.border = border;
          layout.margin = margin;
          self.set_unrounded_layout(child, &layout);
        }
        continue;
      }
      let margins = margin.top + margin.bottom;
      let offset = if items == 0 { 0. } else { gap };
      let mut top = total + offset + margin.top;
      let mut left = inset.left + margin.left;
      let mut width = width;
      let mut drop = 0.;
      // `plain` keeps sizing keywords and other alignments out of the other columns.
      let align = self_align.unwrap_or(aligned).keyword;
      // A width that is a function of the content sizes measures once, in the room.
      let keyword = content(&self.slots[usize::from(child)]);
      let content = keyword && !table(&self.slots[usize::from(child)]);
      let mut fit = None;
      if floating
        && (content
          || sized_by.is_sizing_keyword()
          || sized_by.is_auto()
            && !matches!(
              align,
              AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
            ))
      {
        let mut probe = |space| {
          let probe = input(
            RunMode::ComputeSize,
            taffy::RequestedAxis::Horizontal,
            None,
            space,
          );
          self.compute(child, probe, None).size.width
        };
        let room = line - margin.left - margin.right;
        width = match content {
          true => probe(taffy::AvailableSpace::Definite(room.max(0.))),
          false => {
            let low = probe(taffy::AvailableSpace::MinContent);
            let high = probe(taffy::AvailableSpace::MaxContent);
            fit = Some([low, high]);
            high
              .min(room)
              .max(low)
              .maybe_clamp(min, max)
              .max(sides.width)
          }
        };
      }
      if keyword && !(floating && content) {
        let room = (line - margin.left - margin.right).max(0.);
        let probe = input(
          RunMode::ComputeSize,
          taffy::RequestedAxis::Horizontal,
          None,
          taffy::AvailableSpace::Definite(room),
        );
        width = self.compute(child, probe, None).size.width;
      }
      let output = if floating {
        let slot = &self.slots[usize::from(child)];
        let (measured, lines) = (slot.measure.is_some(), slot.style.inline == Inline::Lines);
        // A line box of one paragraph, maybe with absolute boxes like the inline-blocks of its lines.
        let mut lines_of = slot
          .children
          .iter()
          .filter(|&&kid| flow(self.slots[usize::from(kid)].taffy()));
        let leaf = lines
          .then(|| lines_of.next().filter(|_| lines_of.next().is_none()))
          .flatten()
          .copied()
          .filter(|&only| {
            let only = &self.slots[usize::from(only)];
            only.measure.is_some() && only.style.flow & Flow::FLOAT == 0
          });
        if bits & (Flow::CLEAR_LEFT | Flow::CLEAR_RIGHT) != 0 {
          let clear = self.cleared(bits) - origin[1];
          if clear > top {
            (drop, top) = (clear - top, clear);
          }
        }
        let y = origin[1] + top;
        self.floats.retain(|float| float[3] > y);
        let beside = !self.floats.is_empty();
        // `plain` keeps auto margins and other alignments out of the other columns.
        let share = |free: f32| match (auto_left, auto_right, align) {
          (true, true, _) => free.max(0.) / 2.,
          (true, false, _) if bits & Flow::RTL == 0 => free.max(0.),
          (true, false, _) => free,
          (false, false, AlignItemsKeyword::Center) => free / 2.,
          (false, false, AlignItemsKeyword::End | AlignItemsKeyword::FlexEnd) => free,
          _ => 0.,
        };
        let shift = share(line - width - margin.left - margin.right);
        left += shift;
        if auto_left {
          margin.left += shift;
        }
        if bits & Flow::BLOCK != 0
          && (slot.floats || beside)
          && (measured || leaf.is_some() || !lines)
        {
          if measured || leaf.is_some() {
            let target = leaf.unwrap_or(child);
            let own = self.slots[usize::from(target)].taffy();
            let [own_padding, own_border] =
              [own.padding, own.border].map(|edges| edges.resolve_or_zero(Some(inner), calc));
            // A measured block is the target itself: `left` and `y` hold its margins already.
            let (outer, own_margin) = match leaf {
              Some(_) => (
                padding + border,
                own.margin.resolve_or_zero(Some(inner), calc),
              ),
              None => (taffy::Rect::zero(), taffy::Rect::zero()),
            };
            let within = width - outer.left - outer.right - own_margin.left - own_margin.right;
            let content = [
              origin[0] + left + outer.left + own_margin.left + own_padding.left + own_border.left,
              y + outer.top + own_margin.top + own_padding.top + own_border.top,
            ];
            let span =
              within - own_padding.left - own_padding.right - own_border.left - own_border.right;
            let scale = self.scale;
            let mut floats: Vec<[f32; 4]> = Vec::new();
            let mut band = |[left, top, right, bottom]: [f32; 4], side: f32| {
              let sides = if side % 2. == 0. {
                [(right - content[0]).max(0.), 0.]
              } else {
                [0., (content[0] + span - left).max(0.)]
              };
              if sides != [0.; 2] && bottom > content[1] {
                let [top, bottom] = [top - content[1], bottom - content[1]];
                floats.push([top, bottom, sides[0], sides[1]].map(|value| value / scale));
              }
            };
            for &[left, top, right, bottom, side] in &self.floats {
              let shape = (side >= 2.)
                .then(|| self.slots[(side / 2.) as usize - 1].style.outside.as_ref())
                .flatten();
              let Some(shape) = shape else {
                band([left, top, right, bottom], side);
                continue;
              };
              let size = [(right - left) / scale, (bottom - top) / scale];
              let end = side % 2. != 0.;
              for &[above, below, x] in shape.rows(size, end, 1. / scale).iter() {
                let x = left + x * scale;
                let [above, below] = [above, below].map(|y| top + y * scale);
                let (from, to) = if end { (x, right) } else { (left, x) };
                band([from, above, to, below], side);
              }
            }
            let floats = (!floats.is_empty()).then(|| Rc::from(floats));
            let system = (self.window.as_ref().expect("floats need a window"))
              .text_system()
              .clone();
            self.active = true;
            // Like a float, a full layout also when the parent only measures: lines beside floats can
            // measure to another height than they lay out.
            let full = input(
              RunMode::PerformLayout,
              taffy::RequestedAxis::Both,
              Some(within),
              taffy::AvailableSpace::Definite(within),
            );
            let output = system.beside(floats, || self.compute(target, full, None));
            if leaf.is_some() {
              if perform {
                let mut layout = Layout::with_order(0);
                layout.size = output.size;
                layout.location = taffy::Point {
                  x: outer.left + own_margin.left,
                  y: outer.top + own_margin.top,
                };
                layout.padding = own_padding;
                layout.border = own_border;
                layout.margin = own_margin;
                self.set_unrounded_layout(target, &layout);
              }
              // The line box gets the place and the baselines of its lines.
              let row = &mut self.slots[usize::from(child)];
              row.cache.clear();
              row.uncached = true;
              let shift = outer.top + own_margin.top;
              row.baselines = Baselines {
                first: output.baselines.first.map(|base| base + shift),
                last: output.baselines.last.map(|base| base + shift),
              };
              let (contain, first) = (row.taffy().contain, row.baselines.first);
              let size = taffy::Size {
                width,
                height: output.size.height
                  + own_margin.top
                  + own_margin.bottom
                  + outer.top
                  + outer.bottom,
              };
              let mut output = finish(size, border, contain, first);
              output.baselines = self.slots[usize::from(child)].baselines;
              if perform {
                // Like `compute`, the line box places its absolute boxes.
                let mut candidates = taffy::OofCandidates::new();
                for (order, &kid) in self.slots[usize::from(child)].children.iter().enumerate() {
                  if self.slots[usize::from(kid)].taffy().position == taffy::Position::Absolute {
                    let area = |start, end| taffy::AxisStaticPosition {
                      area: taffy::Line { start, end },
                      align: taffy::AxisStaticAlign::from_keyword(taffy::AxisStaticEdge::Start),
                    };
                    candidates.push(taffy::OofCandidate {
                      node: kid,
                      order: order as u32,
                      position: taffy::Position::Absolute,
                      static_position: taffy::Point {
                        x: area(outer.left, size.width - outer.right),
                        y: area(outer.top, size.height - outer.bottom),
                      },
                    });
                  }
                }
                output.oof_candidates = candidates;
                taffy::compute_oof_layout(self, child, &mut output);
              }
              output
            } else {
              output
            }
          } else {
            self.origin = [origin[0] + left, y];
            self.active = true;
            let output = self.compute(child, sized(width), None);
            self.origin = origin;
            output
          }
        } else if beside {
          // A box that makes its own formatting context goes beside the floats, or below them where it
          // doesn't fit.
          let auto = sized_by.is_auto();
          let content = (self.slots[usize::from(child)].style.sizing.as_ref())
            .is_some_and(|sizing| sizing.width.is_some());
          let mut y = y;
          loop {
            // The room must hold the box over its whole height, which depends on its width.
            let (mut tall, mut placed) = (0f32, None);
            for _ in 0..3 {
              let (room, low) = self.beside(edges, y, tall);
              let [from, to] = [
                (edges[0] + if auto_left { 0. } else { margin.left }).max(room[0]),
                (edges[1] - margin.right).min(room[1]),
              ];
              if content {
                let probe = input(
                  RunMode::ComputeSize,
                  taffy::RequestedAxis::Horizontal,
                  None,
                  taffy::AvailableSpace::Definite((to - from).max(0.)),
                );
                width = self.compute(child, probe, None).size.width;
              } else if let Some([low, high]) = fit {
                width = high
                  .min(to - from)
                  .max(low)
                  .maybe_clamp(min, max)
                  .max(sides.width);
              } else if auto {
                width = (to - from).maybe_clamp(min, max).max(sides.width);
              }
              left = from - origin[0] + share(to - from - width);
              if auto_left {
                margin.left = left - inset.left;
              }
              let output = self.compute(child, sized(width), None);
              if table(&self.slots[usize::from(child)]) {
                width = output.size.width;
              }
              let height = output.size.height;
              placed = Some((output, width <= to - from + 0.01, low));
              if height <= tall {
                break;
              }
              tall = height;
            }
            let Some((output, fits, low)) = placed else {
              unreachable!()
            };
            if fits || low == f32::INFINITY {
              break output;
            }
            (drop, y) = (drop + low - y, low);
            top = y - origin[1];
          }
        } else {
          self.compute(child, sized(width), None)
        }
      } else {
        self.compute(child, sized(width), None)
      };
      let height = output.size.height;
      if table(&self.slots[usize::from(child)]) {
        width = width.max(output.size.width);
      }
      // Taffy's content sizes take a fixed height even below the padding, which the box itself doesn't.
      if !floating && styled.tag() == CompactLength::LENGTH_TAG && styled.value() != height {
        return None;
      }
      if perform {
        let mut layout = Layout::with_order(order as u32);
        layout.size = taffy::Size { width, height };
        layout.location = taffy::Point { x: left, y: top };
        // `plain` keeps insets out of the other columns.
        if floating {
          let [x, y] = shift(offsets);
          (layout.location.x, layout.location.y) = (left + x, top + y);
        }
        layout.padding = padding;
        layout.border = border;
        layout.margin = margin;
        self.set_unrounded_layout(child, &layout);
        if items == 0 {
          let base = output.baselines.first.unwrap_or(height);
          // Like Taffy, the baseline of a scroll container is inside its box.
          let scrolls = (self.slots[usize::from(child)].taffy().overflow.y).is_scroll_container();
          first = Some(
            top
              + if scrolls {
                base.min(height).max(0.)
              } else {
                base
              },
          );
        }
      }
      total += offset + margins + height + drop;
      hypothetical += height + margins + drop;
      contents += drop;
      // Like Taffy, an item adds its margins to the content size, also negative ones.
      contents += match available_space.height {
        taffy::AvailableSpace::Definite(_) => (height + margins).max(sides.height),
        _ => height + margins,
      };
      grows |= grow > 0.;
      shrinks |= shrink > 0.;
      items += 1;
    }
    if let Some((floats, outer, ceiling, low)) = context {
      // Like a formatting context root, the box holds its floats.
      let reach = self.reach - inset.top - contents;
      if reach > 0. {
        contents += reach;
        hypothetical += reach;
      }
      (self.floats, self.origin, self.ceiling, self.reach) = (floats, outer, ceiling, low);
    }
    let gaps = if items <= 1 {
      0.
    } else {
      gap * (items - 1) as f32
    };
    let (outer, inner_main) = match fixed {
      Some(height) => {
        let inner = height - main;
        (inner + main, inner)
      }
      None => {
        let content = match available_space.height {
          taffy::AvailableSpace::Definite(_) => contents + gaps + main,
          _ => 0f32.max(contents + gaps) + main,
        };
        let outer = content.maybe_clamp(min.height, max.height).max(main);
        (outer, (outer - main).max(0.))
      }
    };
    let free = inner_main - (gaps + hypothetical);
    let packed = matches!(
      justify,
      AlignContentKeyword::Normal
        | AlignContentKeyword::Start
        | AlignContentKeyword::FlexStart
        | AlignContentKeyword::Stretch
    );
    if free != 0. && (!packed || free > 0. && grows || free < 0. && shrinks) && !floating {
      return None;
    }
    if !perform {
      let width = if axis == taffy::RequestedAxis::Vertical {
        0.
      } else {
        width.max(cross)
      };
      return Some(LayoutOutput::from_outer_size(taffy::Size {
        width,
        height: outer,
      }));
    }
    let size = taffy::Size {
      width: width.max(cross),
      height: outer,
    };
    // Floats take this path whatever the alignment, so it aligns the content after placing it.
    let lift = match justify {
      AlignContentKeyword::Center
      | AlignContentKeyword::SpaceAround
      | AlignContentKeyword::SpaceEvenly => 0.5,
      AlignContentKeyword::End | AlignContentKeyword::FlexEnd => 1.,
      _ => 0.,
    };
    if lift > 0. {
      let (mut above, mut below) = (f32::INFINITY, f32::NEG_INFINITY);
      for &child in &self.slots[index].children {
        let slot = &self.slots[usize::from(child)];
        if flow(slot.taffy()) {
          let layout = &slot.layout;
          above = above.min(layout.location.y - layout.margin.top);
          below = below.max(layout.location.y + layout.size.height + layout.margin.bottom);
        }
      }
      let mut free = size.height - inset.top - inset.bottom - (below - above);
      if self.slots[index].style.safe {
        free = free.max(0.);
      }
      let shift = inset.top - above + free * lift;
      if above.is_finite() && shift != 0. {
        for at in 0..self.slots[index].children.len() {
          let child = usize::from(self.slots[index].children[at]);
          if flow(self.slots[child].taffy()) {
            self.slots[child].layout.location.y += shift;
          }
        }
      }
    }
    let mut candidates = taffy::OofCandidates::new();
    for order in 0..self.slots[index].children.len() {
      let child = self.slots[index].children[order];
      let style = self.slots[usize::from(child)].taffy();
      if style.display == taffy::Display::None {
        self.hide(child, order);
      } else if style.position == taffy::Position::Absolute {
        let area = |start, end| taffy::AxisStaticPosition {
          area: taffy::Line { start, end },
          align: taffy::AxisStaticAlign::from_keyword(taffy::AxisStaticEdge::Start),
        };
        candidates.push(taffy::OofCandidate {
          node: child,
          order: order as u32,
          position: style.position,
          static_position: taffy::Point {
            x: area(inset.left, size.width - inset.right),
            y: area(inset.top, size.height - inset.bottom),
          },
        });
      }
    }
    let mut output = finish(size, border, contain, first);
    output.oof_candidates = candidates;
    Some(output)
  }

  /// In a column, a baseline runs along the cross axis, so like Chrome the items that align on their first or last
  /// baselines share their line-left edge, as a group at the start or the end side of the column.
  pub(super) fn group_baselines(&mut self, index: usize, parent_width: Option<f32>, width: f32) {
    use taffy::ResolveOrZero;
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let style = self.slots[index].taffy();
    let rtl = style.direction == taffy::Direction::Rtl;
    let inset = style.padding.resolve_or_zero(parent_width, calc)
      + style.border.resolve_or_zero(parent_width, calc);
    let [left, right] = [inset.left, width - inset.right];
    let align = self.slots[index].style.align_items;
    for last in [false, true] {
      let kind = if last {
        AlignItems::LastBaseline
      } else {
        AlignItems::Baseline
      };
      let members: Vec<usize> = (self.slots[index].children.iter())
        .map(|&child| usize::from(child))
        .filter(|&child| {
          let slot = &self.slots[child];
          slot.taffy().position != taffy::Position::Absolute
            && slot.taffy().display != taffy::Display::None
            && slot.style.align_self.or(align) == Some(kind)
        })
        .collect();
      if members.is_empty() {
        continue;
      }
      let wide = members.iter().fold(0f32, |wide, &child| {
        let layout = &self.slots[child].layout;
        wide.max(layout.size.width + layout.margin.left + layout.margin.right)
      });
      let x = if rtl != last { right - wide } else { left };
      for child in members {
        let slot = &mut self.slots[child];
        let at = x + slot.layout.margin.left;
        if slot.layout.location.x != at {
          slot.layout.location.x = at;
          if !self.exact {
            changed(self.slots, child);
          }
        }
      }
    }
  }

  /// Places a float with its margin box `size` at or below `y`, between `edges`, like CSS 2 9.5.1.
  fn place(
    &mut self,
    edges: [f32; 2],
    size: [f32; 2],
    mut y: f32,
    bits: u8,
    node: NodeId,
  ) -> [f32; 2] {
    let right = bits & Flow::RIGHT != 0;
    let shape = match self.slots[usize::from(node)].style.outside {
      Some(_) => 2. * (usize::from(node) + 1) as f32,
      None => 0.,
    };
    // The flow only moves down, so floats that ended above it can't touch this one or the boxes after it.
    self.floats.retain(|float| float[3] > y);
    y = y.max(self.ceiling).max(self.cleared(bits));
    loop {
      let (room, low) = self.beside(edges, y, size[1]);
      if room[1] - room[0] >= size[0] - 0.01 || low == f32::INFINITY {
        let x = if right { room[1] - size[0] } else { room[0] };
        self.floats.push([
          x,
          y,
          x + size[0],
          y + size[1],
          f32::from(u8::from(right)) + shape,
        ]);
        (self.ceiling, self.reach) = (self.ceiling.max(y), self.reach.max(y + size[1]));
        return [x, y];
      }
      y = low;
    }
  }

  /// The room between the floats beside `y..y + height`, and the first bottom of those floats.
  fn beside(&self, edges: [f32; 2], y: f32, height: f32) -> ([f32; 2], f32) {
    self
      .floats
      .iter()
      .fold((edges, f32::INFINITY), |(room, low), float| {
        if float[1] < y + height.max(0.01) && float[3] > y {
          let room = match float[4] % 2. == 0. {
            true => [room[0].max(float[2]), room[1]],
            false => [room[0], room[1].min(float[0])],
          };
          (room, low.min(float[3]))
        } else {
          (room, low)
        }
      })
  }

  /// The bottom of the floats that `bits` clears.
  fn cleared(&self, bits: u8) -> f32 {
    self.floats.iter().fold(f32::NEG_INFINITY, |bottom, float| {
      let side = if float[4] % 2. == 0. {
        Flow::CLEAR_LEFT
      } else {
        Flow::CLEAR_RIGHT
      };
      if bits & side != 0 {
        bottom.max(float[3])
      } else {
        bottom
      }
    })
  }

  fn hide(&mut self, child: NodeId, order: usize) {
    self.set_unrounded_layout(child, &Layout::with_order(order as u32));
    self.compute(
      child,
      LayoutInput {
        run_mode: RunMode::PerformLayout,
        sizing_mode: taffy::SizingMode::ContentSize,
        axis: taffy::RequestedAxis::Both,
        known_dimensions: taffy::Size::NONE,
        known_dimensions_are_definite: taffy::Size {
          width: true,
          height: true,
        },
        parent_size: taffy::Size::NONE,
        available_space: taffy::Size {
          width: taffy::AvailableSpace::MaxContent,
          height: taffy::AvailableSpace::MaxContent,
        },
        vertical_margins_are_collapsible: taffy::Line::FALSE,
      },
      None,
    );
  }

  // Taffy puts a box on the next line when it does not fit with the collapsible space that it joins, but CSS hangs
  // the space at the end of a line. Such a box keeps its line through a right margin that is smaller by its
  // overflow. This needs the hypothetical sizes of Taffy's line breaks, so it follows Taffy's flex algorithm.
  pub(super) fn lines(&mut self, node: NodeId, inputs: LayoutInput, start: usize) -> LayoutOutput {
    use taffy::{AvailableSpace, MaybeMath, MaybeResolve, ResolveOrZero};
    let measure = |known_dimensions, parent_size, available_space| LayoutInput {
      known_dimensions,
      known_dimensions_are_definite: taffy::Size {
        width: true,
        height: true,
      },
      parent_size,
      available_space,
      sizing_mode: taffy::SizingMode::ContentSize,
      axis: taffy::RequestedAxis::Horizontal,
      run_mode: RunMode::ComputeSize,
      vertical_margins_are_collapsible: taffy::Line::FALSE,
    };
    self.hung.truncate(start);
    let index = usize::from(node);
    // Warning: Taffy measures a row item without the width of its row, so `compute` gives the item the inner width
    // of the last layout of its row, for its percent padding. Like Chrome, a `min-content` flex basis doesn't cap
    // the content contribution of its item to the content size of its row.
    let style = self.slots[index].taffy();
    if matches!(
      style.flex_direction,
      taffy::FlexDirection::Row | taffy::FlexDirection::RowReverse
    ) {
      let calc = |value, basis| crate::style::resolve_calc(value, basis);
      let parent = inputs.parent_size.width;
      let inset = (style.padding.resolve_or_zero(parent, calc)
        + style.border.resolve_or_zero(parent, calc))
      .horizontal_axis_sum();
      match inputs.known_dimensions.width {
        Some(width) => self.rows.insert(index as u32, width - inset),
        None => self.rows.remove(&(index as u32)),
      };
      if inputs.run_mode == RunMode::ComputeSize
        && inputs.known_dimensions.width.is_none()
        && !inputs.available_space.width.is_definite()
      {
        for at in 0..self.slots[index].children.len() {
          let child = self.slots[index].children[at];
          if self.slots[usize::from(child)].style.flex_basis_content
            == Some(crate::ContentWidth::Min)
          {
            let mut item = self.slots[usize::from(child)].taffy().clone();
            item.flex_basis = taffy::Dimension::auto();
            self.hung.push((child, 0., item));
          }
        }
      }
    }
    let start = self.hung.len();
    let slot = &self.slots[index];
    let style = slot.taffy();
    if slot.style.inline != Inline::Lines
      || style.flex_wrap != taffy::FlexWrap::Wrap
      || !slot
        .children
        .iter()
        .any(|&child| hanging(self.slots, child).is_some())
    {
      return taffy::compute_flexbox_layout(self, node, inputs);
    }
    let LayoutInput {
      known_dimensions,
      parent_size,
      available_space,
      ..
    } = inputs;
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let sides = (style.padding.resolve_or_zero(parent_size.width, calc)
      + style.border.resolve_or_zero(parent_size.width, calc))
    .sum_axes();
    let ratio = style.aspect_ratio;
    let adjust = super::adjust(style, parent_size.width);
    let min = style
      .min_size
      .maybe_resolve(parent_size, calc)
      .maybe_apply_aspect_ratio(ratio)
      .maybe_add(adjust);
    let max = style
      .max_size
      .maybe_resolve(parent_size, calc)
      .maybe_apply_aspect_ratio(ratio)
      .maybe_add(adjust);
    let styled = match inputs.sizing_mode {
      taffy::SizingMode::InherentSize => style
        .size
        .maybe_resolve(parent_size, calc)
        .maybe_apply_aspect_ratio(ratio)
        .maybe_add(adjust)
        .maybe_clamp(min, max),
      taffy::SizingMode::ContentSize => taffy::Size::NONE,
    };
    let known = known_dimensions.or(
      min
        .zip_map(max, |min, max| match (min, max) {
          (Some(min), Some(max)) if max <= min => Some(min),
          _ => None,
        })
        .or(styled)
        .maybe_max(sides),
    );
    let gutter = |overflow| match overflow {
      taffy::Overflow::Scroll => style.scrollbar_width,
      _ => 0.,
    };
    let inset = taffy::Size {
      width: sides.width + gutter(style.overflow.y),
      height: sides.height + gutter(style.overflow.x),
    };
    let definite = inputs.known_dimensions_are_definite.width || known_dimensions.width.is_none();
    let space = |known: Option<f32>, available: AvailableSpace, inset: f32| match known {
      Some(known) => AvailableSpace::Definite((known - inset).max(0.)),
      None => available.maybe_sub(inset).maybe_max(0.),
    };
    let height = space(known.height, available_space.height, inset.height);
    let width = match max.width {
      Some(max) => Some(
        space(known.width, available_space.width, inset.width)
          .into_option()
          .map_or(max, |width| match known.width {
            Some(_) => width,
            None => width.min(max),
          })
          .maybe_max(min.width),
      ),
      None => space(known.width, available_space.width, inset.width).into_option(),
    };
    let (Some(width), true) = (width, definite) else {
      return taffy::compute_flexbox_layout(self, node, inputs);
    };
    if inputs.run_mode == RunMode::ComputeSize
      && known.width.is_some()
      && (known.height.is_some() || inputs.axis == taffy::RequestedAxis::Horizontal)
    {
      return taffy::compute_flexbox_layout(self, node, inputs);
    }
    let inner = known.maybe_sub(inset);
    let percent = taffy::Size {
      width: inner.width.filter(|_| definite),
      ..inner
    };
    let gap = style
      .gap
      .width
      .resolve_or_zero(inner.width.or(Some(0.)), calc);
    let align_items = style.align_items;
    let mut used: Option<f32> = None;
    for at in 0..self.slots[index].children.len() {
      let child = self.slots[index].children[at];
      let item = self.slots[usize::from(child)].taffy();
      if item.position == taffy::Position::Absolute || item.display == taffy::Display::None {
        continue;
      }
      let ratio = item.aspect_ratio;
      let sides = (item.padding.resolve_or_zero(inner.width, calc)
        + item.border.resolve_or_zero(inner.width, calc))
      .sum_axes();
      let adjust = super::adjust(item, inner.width);
      let size = item
        .size
        .maybe_resolve(percent, calc)
        .maybe_apply_aspect_ratio(ratio)
        .maybe_add(adjust);
      let min = item.min_size.maybe_resolve(percent, calc).maybe_add(adjust);
      let max = item.max_size.maybe_resolve(percent, calc).maybe_add(adjust);
      let [low, high] = [min, max].map(|size| size.maybe_apply_aspect_ratio(ratio));
      let margin = item.margin.resolve_or_zero(inner.width, calc);
      // Sizing keywords and flex bases keep Taffy's line breaks.
      if !item.flex_basis.is_auto() || size.width.is_none() && !item.size.width.is_auto() {
        self.hung.truncate(start);
        return taffy::compute_flexbox_layout(self, node, inputs);
      }
      let basis = match size.width {
        Some(width) => width,
        None => {
          let cross = match height {
            AvailableSpace::Definite(height) => AvailableSpace::Definite(
              (inner.height.unwrap_or(height) - margin.top - margin.bottom)
                .max(0.)
                .maybe_clamp(low.height, high.height),
            ),
            AvailableSpace::MinContent => low
              .height
              .map_or(AvailableSpace::MinContent, AvailableSpace::Definite),
            AvailableSpace::MaxContent => high
              .height
              .map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
          };
          let stretch = matches!(
            item.align_self.unwrap_or(align_items).keyword,
            AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
          ) && !item.margin.top.is_auto()
            && !item.margin.bottom.is_auto();
          let known = size.height.maybe_clamp(low.height, high.height);
          let known = known.or(cross.into_option().filter(|_| stretch));
          let input = measure(
            taffy::Size {
              width: None,
              height: known,
            },
            taffy::Size {
              width: None,
              height: inner.height,
            },
            taffy::Size {
              width: AvailableSpace::MaxContent,
              height: cross,
            },
          );
          self.compute(child, input, None).size.width
        }
      };
      // Taffy also clamps by the automatic minimum size, which is never larger than this basis.
      let outer = basis.max(sides.width).maybe_clamp(
        Some(
          min
            .width
            .unwrap_or(0.)
            .maybe_max(low.width)
            .max(sides.width),
        ),
        high.width,
      ) + (margin.left + margin.right);
      let Some(line) = used else {
        used = Some(outer);
        continue;
      };
      // In Taffy's order of sums, so both agree on each break.
      let line = line + (outer + gap);
      used = Some(line);
      if line <= width {
        continue;
      }
      used = Some(outer);
      let Some(space) = hanging(self.slots, child) else {
        continue;
      };
      let input = measure(
        taffy::Size::NONE,
        taffy::Size::NONE,
        taffy::Size {
          width: AvailableSpace::MaxContent,
          height: AvailableSpace::MaxContent,
        },
      );
      let hang = self.compute(space, input, None).size.width;
      if line - hang <= width {
        // A little more, so Taffy's sum with the new margin can't round above the line.
        let overflow = line - width + 1e-3;
        let mut style = self.get_flexbox_child_style(child).clone();
        style.margin.right = taffy::LengthPercentageAuto::length(margin.right - overflow);
        self.hung.push((child, overflow, style));
        used = Some(width);
      }
    }
    taffy::compute_flexbox_layout(self, node, inputs)
  }

  /// Lays out a box whose lines are orthogonal to its parent: the box in its frame, with the axes swapped. Its height
  /// is the width of the lines, from its style or its parent, or else the width that fits its content in its room.
  pub(super) fn turned(
    &mut self,
    turn: crate::Turn,
    frame: NodeId,
    inner: NodeId,
    inputs: LayoutInput,
  ) -> LayoutOutput {
    use taffy::{MaybeMath, MaybeResolve, ResolveOrZero};
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let parent = taffy::Size {
      width: inputs.parent_size.height,
      height: inputs.parent_size.width,
    };
    let input = |known: taffy::Size<Option<f32>>, width, run_mode, axis| LayoutInput {
      run_mode,
      sizing_mode: taffy::SizingMode::InherentSize,
      axis,
      known_dimensions: known,
      known_dimensions_are_definite: taffy::Size {
        width: known.width.is_some(),
        height: known.height.is_some(),
      },
      parent_size: parent,
      available_space: taffy::Size {
        width,
        height: known.height.map_or(
          taffy::AvailableSpace::MaxContent,
          taffy::AvailableSpace::Definite,
        ),
      },
      ..inputs
    };
    let style = self.slots[usize::from(inner)].taffy();
    let own = style.size.maybe_resolve(parent, calc);
    let [min, max] = [style.min_size, style.max_size].map(|size| size.maybe_resolve(parent, calc));
    let inline = (own.width)
      .or(inputs.known_dimensions.height)
      .map(|inline| inline.maybe_clamp(min.width, max.width))
      .unwrap_or_else(|| {
        let room = match inputs.available_space.height {
          taffy::AvailableSpace::Definite(room) => room,
          _ => turn.room * self.scale,
        };
        let mut content = |space| {
          let input = input(
            taffy::Size::NONE,
            space,
            RunMode::ComputeSize,
            taffy::RequestedAxis::Horizontal,
          );
          self.compute_child_layout(inner, input).size.width
        };
        let least = content(taffy::AvailableSpace::MinContent);
        (content(taffy::AvailableSpace::MaxContent)
          .min(room)
          .max(least))
        .maybe_clamp(min.width, max.width)
      });
    let width = taffy::AvailableSpace::Definite(inline);
    let block = (own.height)
      .or(inputs.known_dimensions.width.filter(|_| turn.fill))
      .map(|block| block.maybe_clamp(min.height, max.height))
      .unwrap_or_else(|| {
        let known = taffy::Size {
          width: Some(inline),
          height: None,
        };
        let input = input(
          known,
          width,
          RunMode::ComputeSize,
          taffy::RequestedAxis::Vertical,
        );
        self.compute_child_layout(inner, input).size.height
      });
    if inputs.run_mode == RunMode::PerformLayout {
      let known = taffy::Size {
        width: Some(inline),
        height: Some(block),
      };
      let input = input(
        known,
        width,
        RunMode::PerformLayout,
        taffy::RequestedAxis::Both,
      );
      self.compute_child_layout(inner, input);
      let style = self.slots[usize::from(inner)].taffy();
      let mut layout = Layout::with_order(0);
      layout.size = taffy::Size {
        width: inline,
        height: block,
      };
      layout.padding = style.padding.resolve_or_zero(parent.width, calc);
      layout.border = style.border.resolve_or_zero(parent.width, calc);
      self.set_unrounded_layout(inner, &layout);
      let mut layout = Layout::with_order(0);
      layout.size = taffy::Size {
        width: block,
        height: inline,
      };
      self.set_unrounded_layout(frame, &layout);
    }
    LayoutOutput::from_outer_size(taffy::Size {
      width: block,
      height: inline,
    })
  }

  pub(super) fn measure(&mut self, index: usize, inputs: LayoutInput) -> LayoutOutput {
    let scale = self.scale;
    if let Some(stand) = (self.slots[index].state.as_ref())
      .filter(|_| matches!(self.slots[index].kind, Kind::Measured))
      .and_then(|state| state.downcast_ref::<crate::StandIn>())
    {
      use taffy::{MaybeMath, MaybeResolve, ResolveOrZero};
      let style = self.slots[index].taffy();
      let calc = |value, basis| crate::style::resolve_calc(value, basis);
      let sizes = stand.sizes.map(|size| size * scale);
      let [low, high, fit, room, ..] = sizes;
      let [guess_width, guess_height] = stand.guess.map(|size| size * scale);
      let known = match inputs.sizing_mode {
        taffy::SizingMode::InherentSize => inputs
          .known_dimensions
          .or(style.size.maybe_resolve(inputs.parent_size, calc)),
        taffy::SizingMode::ContentSize => inputs.known_dimensions,
      };
      let edges = (style
        .padding
        .resolve_or_zero(inputs.parent_size.width, calc)
        + style.border.resolve_or_zero(inputs.parent_size.width, calc))
      .sum_axes();
      let [least, most] = match inputs.sizing_mode {
        taffy::SizingMode::InherentSize => {
          [style.min_size, style.max_size].map(|size| size.maybe_resolve(inputs.parent_size, calc))
        }
        taffy::SizingMode::ContentSize => [taffy::Size::NONE; 2],
      };
      let (mut missed, mut guessed) = (0, false);
      let mut take = |size: f32, bit, guess| match size.is_nan() {
        true => {
          missed |= bit;
          guess
        }
        false => size,
      };
      let width = known
        .width
        .unwrap_or_else(|| match inputs.available_space.width {
          taffy::AvailableSpace::MinContent => take(low, 1, guess_width),
          taffy::AvailableSpace::MaxContent => take(high, 2, guess_width),
          taffy::AvailableSpace::Definite(space) if !low.is_nan() && !high.is_nan() => {
            space.min(high).max(low)
          }
          taffy::AvailableSpace::Definite(space) if (space - room).abs() <= 0.01 * scale => fit,
          taffy::AvailableSpace::Definite(_) => take(f32::NAN, 4, guess_width),
        });
      let height = match known.height {
        Some(height) => height,
        None
          if inputs.run_mode == RunMode::ComputeSize
            && inputs.axis == taffy::RequestedAxis::Horizontal =>
        {
          0.
        }
        // Warning: blocks keep their height only in the room of their last layout, which the spacer checks in
        // prepaint, so a height in another room is no content size of the boxes around.
        None if !stand.room.is_nan() => {
          // Warning: a column flex box that doesn't stretch the spacer gives it its content width, and the blocks
          // their room.
          let parent = self.slots[index].parent;
          let room = match inputs.available_space.width {
            taffy::AvailableSpace::Definite(space)
              if known.width.is_none()
                && parent != NONE
                && matches!(
                  self.slots[parent as usize].taffy().flex_direction,
                  taffy::FlexDirection::Column | taffy::FlexDirection::ColumnReverse
                )
                && self.slots[parent as usize].style.display == Display::Flex =>
            {
              space
            }
            _ => width,
          };
          guessed = (room - stand.room * scale).abs() > 0.5 * scale;
          sizes[5]
        }
        None => {
          let at = (4..10)
            .step_by(2)
            .find(|&at| (width - sizes[at]).abs() <= 0.01 * scale);
          take(at.map_or(f32::NAN, |at| sizes[at + 1]), 8, guess_height)
        }
      };
      let size = taffy::Size { width, height }
        .maybe_clamp(least, most)
        .maybe_max(edges.map(Some));
      let output = LayoutOutput {
        margins_can_collapse_through: size.height == 0. && edges.height == 0.,
        ..LayoutOutput::from_outer_size(size)
      };
      // Warning: the content of a measured box reaches the scroll range, and the boxes that a spacer stands for can
      // be wider than the spacer.
      if inputs.run_mode == RunMode::PerformLayout {
        let content = size - edges;
        self.slots[index].measured = taffy::Size {
          width: content.width.max(guess_width - edges.width),
          ..content
        };
      }
      self.guesses += u32::from(missed != 0 || guessed);
      if missed != 0 && !self.exact {
        stand.missed.set(stand.missed.get() | missed);
      }
      return output;
    }
    let holder = match self.slots[index].children.is_empty() {
      true => self.slots[index].parent,
      false => index as u32,
    };
    if inputs.known_dimensions.width.is_none()
      && !matches!(
        inputs.available_space.width,
        taffy::AvailableSpace::Definite(_)
      )
      && holder != NONE
      && let Some(mut widths) =
        (self.window.as_deref_mut()).map(|window| mem::take(&mut window.atoms))
    {
      widths.clear();
      let width = match self.slots[index].text.white_space {
        crate::WhiteSpace::Normal => inputs.available_space.width,
        _ => taffy::AvailableSpace::MaxContent,
      };
      for at in 0..self.slots[holder as usize].children.len() {
        let atom = self.slots[holder as usize].children[at];
        if self.slots[usize::from(atom)].style.atom {
          let input = LayoutInput {
            run_mode: RunMode::ComputeSize,
            sizing_mode: taffy::SizingMode::ContentSize,
            axis: taffy::RequestedAxis::Horizontal,
            known_dimensions: taffy::Size::NONE,
            parent_size: taffy::Size::NONE,
            available_space: taffy::Size {
              width,
              height: taffy::AvailableSpace::MaxContent,
            },
            ..inputs
          };
          let found = self.slots[usize::from(atom)].cache.get(&input);
          let found = found.unwrap_or_else(|| self.compute(atom, input, None));
          widths.push(found.size.width / scale);
        }
      }
      self.window.as_deref_mut().unwrap().atoms = widths;
    }
    let mut window = self.window.as_deref_mut();
    let banded = (window.as_ref()).is_some_and(|window| window.text_system().has_floats());
    let Slot {
      stretched,
      cold,
      measure,
      style,
      text,
      measured: kept,
      banded: was,
      ..
    } = &mut self.slots[index];
    let mut taffy = cold
      .as_ref()
      .and_then(|cold| cold.limited.as_deref())
      .or(stretched.as_deref())
      .unwrap_or(&style.taffy);
    // Taffy takes the ratio of the border box for a leaf, so `compute()` gives a content box its sizes.
    let unratioed;
    if taffy.aspect_ratio.is_some() && taffy.box_sizing == taffy::BoxSizing::ContentBox {
      unratioed = taffy::Style {
        aspect_ratio: None,
        ..taffy.clone()
      };
      taffy = &unratioed;
    }
    use taffy::ResolveOrZero;
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let width = inputs.parent_size.width;
    let padding = taffy.padding.resolve_or_zero(width, calc);
    let border = taffy.border.resolve_or_zero(width, calc);
    // Taffy passes the known border box size, but measure functions take the content box, like `available`.
    let inset = (padding + border).sum_axes();
    let mut baselines = None;
    let mut row_ends = None;
    let mut content = None;
    let mut output = taffy::compute_leaf_layout(inputs, taffy, calc, |known, available| {
      let Some(measure) = measure else {
        return taffy::Size::ZERO;
      };
      let window = window.as_mut().expect("a measure needs a window");
      let known = size(
        known
          .width
          .map(|value| Pixels((value - inset.width).max(0.) / scale)),
        known
          .height
          .map(|value| Pixels((value - inset.height).max(0.) / scale)),
      );
      let available = size(
        AvailableSpace::unscaled(available.width, scale),
        AvailableSpace::unscaled(available.height, scale),
      );
      let (measured, lines) = measure(text, known, available, window);
      baselines = lines;
      row_ends = window.row_ends.take();
      let size = taffy::Size {
        width: (measured.width.0.max(0.) * scale * 64.).ceil() / 64.,
        height: (measured.height.0.max(0.) * scale * 64.).ceil() / 64.,
      };
      content = Some(size);
      size
    });
    let perform = inputs.run_mode == RunMode::PerformLayout;
    let remeasured =
      perform && content.is_some_and(|content| mem::replace(kept, content) != content);
    // Lines beside floats can change without a new size, and the place of each line comes from prepaint.
    let rebanded = perform && content.is_some() && (mem::replace(was, banded) || banded);
    if let Some([first, last]) = baselines.filter(|_| style.baseline != Baseline::None) {
      let top = padding.top + border.top;
      output.baselines = Baselines {
        first: Some(first.0 * scale + top),
        last: Some(last.0 * scale + top),
      };
    }
    // A measure that shaped the text again drops the place of its lines, also when layout takes the final size
    // from its cache, so prepaint must place the box again.
    let unplaced = content.is_some()
      && (self.slots[index].state.as_ref())
        .and_then(|state| state.downcast_ref::<TextState>())
        .is_some_and(TextState::unplaced);
    if perform && content.is_some() {
      let slot = &mut self.slots[index];
      if row_ends.is_some() || slot.row_ends().is_some() {
        slot.cold_mut().row_ends = row_ends;
      }
    }
    if rebanded || unplaced {
      changed(self.slots, index);
    } else if remeasured {
      unfar(self.slots, index);
    }
    output
  }

  pub(super) fn baselines(&self, index: usize, output: &LayoutOutput) -> Baselines {
    let slot = &self.slots[index];
    let style = slot.taffy();
    let baseline = slot.style.baseline;
    let first = output.baselines.first;
    if matches!(baseline, Baseline::Bottom | Baseline::Middle) {
      let bottom = Some(if baseline == Baseline::Middle {
        output.size.height / 2.
      } else {
        output.size.height
      });
      return Baselines {
        first: bottom,
        last: bottom,
      };
    }
    if slot.children.is_empty() {
      let Baselines { first, last } = output.baselines;
      return Baselines {
        first: if baseline == Baseline::Last {
          last
        } else {
          first
        },
        last,
      };
    }
    let children = slot
      .children
      .iter()
      .map(|&child| &self.slots[usize::from(child)])
      // Like in CSS, floats give their block no baseline.
      .filter(|child| {
        child.taffy().position != taffy::Position::Absolute
          && child.taffy().display != taffy::Display::None
          && child.style.flow & Flow::FLOAT == 0
      });
    let at = |child: &Slot, value: f32| child.layout.location.y + value;
    let source = slot
      .children
      .iter()
      .map(|&child| &self.slots[usize::from(child)])
      .find(|child| child.style.baseline_source)
      .map(|child| {
        at(
          child,
          child.baselines.first.unwrap_or(child.layout.size.height),
        )
      });
    let row = slot.style.display == Display::Flex
      && matches!(
        style.flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
      );
    let (first, last) = match baseline {
      _ if style.contain.suppresses_baseline() => (None, None),
      _ if source.is_some() => (source, source),
      Baseline::First if slot.style.display == Display::Flex && !row => {
        let mut items = children;
        let item = match style.flex_direction {
          FlexDirection::ColumnReverse => items.next(),
          _ => items.next_back(),
        };
        let last = item.and_then(|child| Some(at(child, child.baselines.last?)));
        (first, last.or(first))
      }
      Baseline::First if !row => (first, first),
      Baseline::FirstOnly => (first, None),
      // The grid layout gives the baselines of its first and last rows.
      _ if slot.style.grid.is_some() => (first, output.baselines.last),
      _ if row => {
        let last = children
          .rev()
          .find(|child| {
            child
              .taffy()
              .align_self
              .unwrap_or(style.align_items)
              .keyword
              == AlignItemsKeyword::Baseline
          })
          .map(|child| {
            let baselines = child.baselines;
            at(
              child,
              baselines
                .last
                .or(baselines.first)
                .unwrap_or(child.layout.size.height),
            )
          })
          .or(first);
        (first, last)
      }
      _ => (
        children
          .clone()
          .find_map(|child| Some(at(child, child.baselines.first?))),
        // Like Chrome, the last line of a block comes from no table in it.
        children
          .rev()
          .filter(|child| (child.style.grid.as_deref()).is_none_or(|grid| grid.table.is_none()))
          .find_map(|child| Some(at(child, child.baselines.last?))),
      ),
    };
    Baselines {
      first: if baseline == Baseline::Last {
        last
      } else {
        first
      },
      last,
    }
  }
}
