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
      shrink: f32,
      basis: f32,
      // The padding and borders on the main axis, summed as Taffy sums them for the inner flex basis and for the
      // automatic minimum.
      edges: f32,
      inset: f32,
      // The automatic minimum, which only a shrink needs when the basis comes from the content.
      floor: Option<f32>,
      width: Option<f32>,
      limit: Option<f32>,
      known: taffy::Size<Option<f32>>,
      spaced: taffy::AvailableSpace,
      hypothetical: f32,
      target: f32,
      frozen: bool,
      violation: f32,
    }
    let measure = |tree: &mut Self, item: &Item, width: taffy::AvailableSpace| {
      tree
        .compute(
          item.node,
          LayoutInput {
            run_mode: RunMode::ComputeSize,
            sizing_mode: taffy::SizingMode::ContentSize,
            axis: taffy::RequestedAxis::Horizontal,
            known_dimensions: item.known,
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
              height: item.spaced,
            },
            vertical_margins_are_collapsible: taffy::Line::FALSE,
          },
          None,
        )
        .size
        .width
    };
    // The minimum of an item without one in its style: its min-content width, at most its width and max width.
    let automatic = |tree: &mut Self, item: &Item| {
      measure(tree, item, taffy::AvailableSpace::MinContent)
        .maybe_min(item.width)
        .maybe_min(item.limit)
        .maybe_max(Some(item.inset))
    };
    let stretches = |child: &taffy::Style| {
      child.display != taffy::Display::None
        && matches!(
          child.align_self.unwrap_or(align_items).keyword,
          AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
        )
        && child.size.height.is_auto()
    };
    let children = &self.slots[index].children;
    if inner.1.is_none()
      && (children.iter()).any(|&child| stretches(self.slots[usize::from(child)].taffy()))
    {
      return None;
    }
    let mut items = Vec::with_capacity(children.len());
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
      let stretch = stretches(style);
      let floor = min
        .width
        .or(style.overflow.x.is_scroll_container().then_some(0.));
      let basis = style.flex_basis.maybe_resolve(Some(inner.0), calc);
      let auto = style.flex_basis.is_auto();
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
      let mut item = Item {
        node: child,
        order: order as u32,
        margin,
        padding,
        border,
        stretch,
        center: align == AlignItemsKeyword::Center,
        cross: size.height.map(|height| height.max(lines.height)),
        sides: lines.height,
        scrolls: style.overflow.y.is_scroll_container(),
        grow: style.flex_grow,
        shrink: style.flex_shrink,
        basis: 0.,
        edges: lines.width,
        inset: edges.left + edges.right,
        floor,
        width: size.width,
        limit: max.width,
        known: taffy::Size {
          width: None,
          height: size
            .height
            .or(stretch.then(|| spaced.into_option()).flatten()),
        },
        spaced,
        hypothetical: 0.,
        target: 0.,
        frozen: style.flex_grow == 0. && style.flex_shrink == 0.,
        violation: 0.,
      };
      let (basis, set) = match (basis, size.width) {
        (Some(basis), _) => (basis, true),
        (None, Some(width)) if auto => (width, false),
        _ => (
          measure(self, &item, taffy::AvailableSpace::MaxContent),
          false,
        ),
      };
      // A basis from the content is at least the automatic minimum, so only a shrink reads that minimum.
      if set && item.floor.is_none() {
        item.floor = Some(automatic(self, &item));
      }
      item.basis = basis.max(lines.width);
      let lowest = (item.floor.unwrap_or(0.))
        .maybe_max(min.width)
        .maybe_max(Some(edges.left + edges.right));
      item.hypothetical = item.basis.maybe_clamp(Some(lowest), max.width);
      item.target = item.hypothetical;
      items.push(item);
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
    // As in Taffy, in its order of sums.
    let (growing, shrinking) = (used < inner.0, used > inner.0);
    if shrinking {
      for at in 0..items.len() {
        if items[at].floor.is_none() {
          items[at].floor = Some(automatic(self, &items[at]));
        }
      }
    }
    if growing || shrinking {
      for item in &mut items {
        item.frozen |= match growing {
          true => item.basis > item.hypothetical,
          false => item.basis < item.hypothetical,
        };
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
        let unfrozen = || items.iter().filter(|item| !item.frozen);
        let grows = unfrozen().fold(0., |sum, item| sum + item.grow);
        let shrinks = unfrozen().fold(0., |sum, item| sum + item.shrink);
        let free = match (growing, grows < 1., shrinks < 1.) {
          (true, true, _) => (initial * grows - gaps).min(inner.0 - used),
          (false, _, true) => (initial * shrinks - gaps).max(inner.0 - used),
          _ => inner.0 - used,
        };
        let scaled: f32 = unfrozen()
          .map(|item| (item.basis - item.edges) * item.shrink)
          .sum();
        if free.is_normal() {
          for item in items.iter_mut().filter(|item| !item.frozen) {
            if growing && grows > 0. {
              item.target = item.basis + free * (item.grow / grows);
            } else if shrinking && shrinks > 0. && scaled > 0. {
              item.target = item.basis + free * ((item.basis - item.edges) * item.shrink / scaled);
            }
          }
        }
        let mut total = 0.;
        for item in items.iter_mut().filter(|item| !item.frozen) {
          let clamped = item.target.maybe_clamp(item.floor, item.limit).max(0.);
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
    let height = |item: &Item| match (item.stretch, item.cross) {
      (true, _) => stretched.map(|line| (line - (item.margin.top + item.margin.bottom)).max(0.)),
      (false, height) => height,
    };
    // A known height below the padding and borders needs Taffy, so this is checked before any item lays out.
    if (items.iter()).any(|item| height(item).is_some_and(|height| height < item.sides)) {
      return None;
    }
    let mut outputs = Vec::with_capacity(items.len());
    for item in &items {
      let margins = item.margin.top + item.margin.bottom;
      let available = space
        .map_definite_value(|value| (value - margins).max(0.))
        .maybe_max(item.sides);
      let height = height(item);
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
    use crate::Collapse;
    use taffy::{
      AlignContentKeyword, CollapsibleMarginSet, CompactLength, MaybeMath, MaybeResolve,
      ResolveOrZero,
    };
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
    let flags = self.slots[index].style.collapse;
    let accepts = inputs.vertical_margins_are_collapsible;
    let block = self.slots[index].flow_state & ADJOINING != 0
      || self.slots[index].flow_state & MAY_BE_EMPTY != 0 && (accepts.start || accepts.end);
    if block && known.width.is_none() && axis != taffy::RequestedAxis::Horizontal {
      let own = self.slots[index].taffy();
      let width = (sizing_mode == taffy::SizingMode::InherentSize)
        .then(|| own.size.width.maybe_resolve(parent_size.width, calc))
        .flatten()
        .map(|w| w + super::adjust(own, parent_size.width).width)
        .unwrap_or_else(|| {
          self
            .compute(
              node,
              LayoutInput {
                axis: taffy::RequestedAxis::Horizontal,
                run_mode: RunMode::ComputeSize,
                ..inputs
              },
              None,
            )
            .size
            .width
        });
      self.active = joined;
      return Some(self.compute(
        node,
        LayoutInput {
          known_dimensions: taffy::Size {
            width: Some(width),
            ..known
          },
          ..inputs
        },
        None,
      ));
    }
    if self.slots[index].flow_state & HAS_FLOATS != 0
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
      && ((self.slots[index].flow_state & HAS_FLOATS != 0) || column())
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
    let floating = joined || (self.slots[index].flow_state & HAS_FLOATS != 0);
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
        && !block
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
    let simple = block
      || self.slots[index].children.iter().all(|&child| {
        let slot = &self.slots[usize::from(child)];
        let floated = slot.style.flow & Flow::FLOAT != 0;
        let child = slot.taffy();
        match child.position {
          _ if floating && child.position != taffy::Position::Absolute => {
            floated
              || child.box_sizing == taffy::BoxSizing::BorderBox
              || slot.style.sizing.is_some()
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
      .filter(|_| (floating || block) && styled.is_none())
      .map(|ratio| (width - adjust.width) / ratio + adjust.height);
    let fixed = known.height.or(definite.or(styled).or(ratio).maybe_max(pb));
    let main = inset.top + inset.bottom;
    let cross = inset.left + inset.right;
    // The items of a flex column with a fixed height get definite heights, which this path doesn't give, so
    // percent heights in them need flexbox.
    if run_mode == RunMode::ComputeSize
      && (fixed.is_some() && !floating && !block || axis == taffy::RequestedAxis::Horizontal)
      || width.maybe_clamp(min.width, max.width) != width && !floating && !block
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
        mem::take(&mut self.shaped_floats),
      );
      (self.ceiling, self.reach) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
      outer
    });
    let origin = if joined { self.origin } else { [0.; 2] };
    let outer_prune = self.prune_below;
    if floating {
      if !joined {
        self.prune_below = f32::INFINITY;
      } else if let Some(limit) = fixed.or(max.height) {
        // Descendants can overflow this block and pass floats that its next sibling must still clear.
        self.prune_below = self.prune_below.min(origin[1] + limit);
      }
    }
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
    let open_start = block && accepts.start && flags & Collapse::START != 0 && inset.top == 0.;
    let open_end = block
      && accepts.end
      && flags & Collapse::END != 0
      && inset.bottom == 0.
      && (style.size.height.is_auto()
        || (self.slots[index].style.sizing.as_ref()).is_some_and(|sizing| sizing.height.is_some()))
      && style.aspect_ratio.is_none();
    let trim_start = flags & Collapse::TRIM_START != 0;
    let trim_end = flags & Collapse::TRIM_END != 0;
    let mut leading = true;
    let mut cleared_empty = false;
    let mut pending = CollapsibleMarginSet::ZERO;
    let mut leading_margin = CollapsibleMarginSet::ZERO;
    let mut total = inset.top;
    let mut float_group = None;
    let (mut items, mut hypothetical, mut contents, mut grows, mut shrinks) =
      (0, 0., 0., false, false);
    let mut first = None;
    // `plain` keeps percent heights out of the other columns.
    let tall = fixed
      .filter(|_| {
        floating
          || block
            && (styled.is_some() || ratio.is_some() || inputs.known_dimensions_are_definite.height)
      })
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
      if block {
        for (used, length) in [
          (&mut margin.top, style.margin.top),
          (&mut margin.bottom, style.margin.bottom),
        ] {
          if *used != 0. && length.into_raw().tag() != CompactLength::LENGTH_TAG {
            *used = crate::geometry::to_layout_unit(*used, 1.);
          }
        }
      }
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
      let collapse_child = block && self.slots[usize::from(child)].style.flow & Flow::FLOAT == 0;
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
        vertical_margins_are_collapsible: if collapse_child {
          taffy::Line::TRUE
        } else {
          taffy::Line::FALSE
        },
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
      let bits = if floating || block {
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
        let flow_top = origin[1]
          + total
          + if block && !(leading && (open_start || trim_start)) {
            pending.resolve()
          } else {
            0.
          };
        if flow_top >= self.ceiling {
          self
            .floats
            .retain(|float| float.rect[3] > flow_top.min(self.prune_below));
        }
        let mut source_top = flow_top;
        let mut text_start = flow_top;
        let mut source = None;
        let (until, target) = *float_group.get_or_insert_with(|| {
          let children = &self.slots[index].children;
          let end = children[order + 1..]
            .iter()
            .position(|&kid| self.slots[usize::from(kid)].style.flow & Flow::FLOAT == 0)
            .map_or(children.len(), |after| order + 1 + after);
          let target = children.get(end).and_then(|&kid| {
            let slot = &self.slots[usize::from(kid)];
            if slot.style.float_offsets.is_some() {
              Some(kid)
            } else if slot.style.inline == Inline::Lines {
              slot
                .children
                .iter()
                .copied()
                .find(|&item| self.slots[usize::from(item)].style.float_offsets.is_some())
            } else {
              None
            }
          });
          (end, target)
        });
        if let Some(target) = target
          && let Some(at) = self.slots[usize::from(target)]
            .style
            .float_offsets
            .as_ref()
            .and_then(|points| points.len().checked_sub(until - order).map(|i| points[i]))
            .filter(|&at| at != 0)
        {
          let system = self
            .window
            .as_ref()
            .expect("floats need a window")
            .text_system()
            .clone();
          source = Some((index_of(target), at));
          let bands = self.text_bands(target, [edges[0], flow_top], line);
          self.active = true;
          let probe = input(
            RunMode::PerformLayout,
            taffy::RequestedAxis::Both,
            Some(line),
            taffy::AvailableSpace::Definite(line),
          );
          let [y, h, free, prefix] = system.probe_float(at as usize, || {
            system.beside(bands, || self.compute(target, probe, None));
          });
          source_top += y * self.scale;
          if free * self.scale < size[0] {
            source_top += h * self.scale;
          } else if prefix > 0.
            && (self.slots[usize::from(child)].style.outside.is_some()
              || self.shaped_floats && self.beside(edges, source_top, h * self.scale).0 == edges)
          {
            // Chrome keeps a full-width source row when a shape affects the exclusion search.
            text_start = source_top + h * self.scale;
          }
        }
        if order + 1 >= until {
          float_group = None;
        }
        let [x, y] = self.place(edges, size, source_top, bits, child, (text_start, source));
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
      let mark = block && self.slots[usize::from(child)].style.mark.is_some();
      let adjoining = pending.collapse_with_margin(margin.top);
      let leading_open = leading && (open_start || trim_start);
      let mut top = total
        + offset
        + if block {
          if mark {
            pending.resolve()
          } else if leading_open {
            0.
          } else {
            adjoining.resolve()
          }
        } else {
          margin.top
        };
      let mut left = inset.left + margin.left;
      let mut width = width;
      let mut drop = 0.;
      // `plain` keeps sizing keywords and other alignments out of the other columns.
      let align = self_align.unwrap_or(aligned).keyword;
      // A width that is a function of the content sizes measures once, in the room.
      let keyword = content(&self.slots[usize::from(child)]);
      let content = keyword && !table(&self.slots[usize::from(child)]);
      let mut fit = None;
      if (floating || block)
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
      if keyword && !((floating || block) && content) {
        let room = (line - margin.left - margin.right).max(0.);
        let probe = input(
          RunMode::ComputeSize,
          taffy::RequestedAxis::Horizontal,
          None,
          taffy::AvailableSpace::Definite(room),
        );
        width = self.compute(child, probe, None).size.width;
      }
      let child_slot = &self.slots[usize::from(child)];
      let mut before_floats = None;
      if block
        && !leading_open
        && bits & Flow::BLOCK != 0
        && child_slot.style.collapse & Collapse::START != 0
        && child_slot.flow_state & ADJOINING != 0
        && (child_slot.flow_state & HAS_FLOATS != 0 || !self.floats.is_empty())
      {
        // Warning: lines wrap at the block's final position, and outgoing floats keep that same origin.
        let outer = (
          mem::take(&mut self.floats),
          self.origin,
          self.ceiling,
          self.reach,
          self.prune_below,
          self.shaped_floats,
        );
        (
          self.origin,
          self.ceiling,
          self.reach,
          self.prune_below,
          self.shaped_floats,
        ) = (
          [0.; 2],
          f32::NEG_INFINITY,
          f32::NEG_INFINITY,
          f32::INFINITY,
          false,
        );
        self.active = true;
        let before = self
          .compute(
            child,
            LayoutInput {
              axis: taffy::RequestedAxis::Vertical,
              run_mode: RunMode::ComputeSize,
              ..sized(width)
            },
            None,
          )
          .top_margin;
        (
          self.floats,
          self.origin,
          self.ceiling,
          self.reach,
          self.prune_below,
          self.shaped_floats,
        ) = outer;
        let predicted = total + adjoining.collapse_with_set(before).resolve();
        if predicted != top && !self.floats.is_empty() {
          before_floats = Some((
            self.floats.clone(),
            self.ceiling,
            self.reach,
            self.shaped_floats,
            predicted,
          ));
        }
        top = predicted;
      }
      let clear = if floating && bits & (Flow::CLEAR_LEFT | Flow::CLEAR_RIGHT) != 0 {
        self.cleared(bits) - origin[1]
      } else {
        f32::NEG_INFINITY
      };
      let mut output = if floating || block {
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
        if clear > top {
          (drop, top) = (clear - top, clear);
        }
        let y = origin[1] + top;
        if floating && y >= self.ceiling {
          self
            .floats
            .retain(|float| float.rect[3] > y.min(self.prune_below));
        }
        let beside = floating
          && !self.floats.is_empty()
          && (y <= self.prune_below || self.floats.iter().any(|float| float.rect[3] > y));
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
          && ((slot.flow_state & HAS_FLOATS != 0) || beside)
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
            let floats = self.text_bands(target, content, span);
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
              let mut height =
                output.size.height + own_margin.top + own_margin.bottom + outer.top + outer.bottom;
              if let Some(size) = row
                .style
                .sizing
                .as_ref()
                .and_then(|sizing| sizing.height.as_deref())
              {
                let style = row.taffy();
                let add = match style.box_sizing {
                  taffy::BoxSizing::ContentBox => outer.top + outer.bottom,
                  taffy::BoxSizing::BorderBox => 0.,
                };
                let [min, max] = [style.min_size.height, style.max_size.height]
                  .map(|size| size.maybe_resolve(tall, calc).maybe_add(add));
                height =
                  content_height(size(height / self.scale), self.scale).maybe_clamp(min, max);
              }
              let size = taffy::Size { width, height };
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
      if let Some((floats, ceiling, reach, shaped, predicted)) = before_floats {
        let y = clear.max(total + adjoining.collapse_with_set(output.top_margin).resolve());
        if y != clear.max(predicted) {
          // Warning: clearance on the first child can hold its margin inside the block.
          (self.floats, self.ceiling, self.reach, self.shaped_floats) =
            (floats, ceiling, reach, shaped);
          self.origin = [origin[0] + left, origin[1] + y];
          self.active = true;
          output = self.compute(child, sized(width), None);
          self.origin = origin;
        }
      }
      let height = output.size.height;
      if table(&self.slots[usize::from(child)]) {
        width = width.max(output.size.width);
      }
      if block && !mark {
        let start = output.top_margin.collapse_with_margin(margin.top);
        let end = output.bottom_margin.collapse_with_margin(margin.bottom);
        let before = pending.collapse_with_set(start);
        let natural = total + if leading_open { 0. } else { before.resolve() };
        let clearance = clear.is_finite()
          && (clear > natural || output.margins_can_collapse_through && clear > total);
        top = if clearance {
          clear.max(natural)
        } else {
          natural + drop
        };
        if leading && !clearance && open_start && !trim_start {
          leading_margin = leading_margin.collapse_with_set(start);
          if output.margins_can_collapse_through {
            leading_margin = leading_margin.collapse_with_set(end);
          }
        }
        if output.margins_can_collapse_through && !clearance {
          pending = before.collapse_with_set(end);
        } else {
          leading = false;
          total = top + height;
          cleared_empty = clearance && output.margins_can_collapse_through;
          if cleared_empty {
            total -= start.resolve();
            pending = start.collapse_with_set(end);
          } else {
            pending = end;
          }
        }
      }
      // Taffy's content sizes take a fixed height even below the padding, which the box itself doesn't.
      if !floating
        && !block
        && styled.tag() == CompactLength::LENGTH_TAG
        && styled.value() != height
      {
        return None;
      }
      if perform {
        let mut layout = Layout::with_order(order as u32);
        layout.size = taffy::Size { width, height };
        layout.location = taffy::Point { x: left, y: top };
        // `plain` keeps insets out of the other columns.
        if floating || block {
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
      if block {
        items += usize::from(!mark);
        continue;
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
    if block {
      contents = total - inset.top;
      if !(trim_end || open_end && !cleared_empty || leading && (open_start || trim_start)) {
        contents += pending.resolve();
      }
      hypothetical = contents;
    }
    self.prune_below = outer_prune;
    if let Some((floats, outer, ceiling, low, shaped)) = context {
      // Like a formatting context root, the box holds its floats.
      let reach = self.reach - inset.top - contents;
      if reach > 0. {
        contents += reach;
        hypothetical += reach;
      }
      (
        self.floats,
        self.origin,
        self.ceiling,
        self.reach,
        self.shaped_floats,
      ) = (floats, outer, ceiling, low, shaped);
    }
    let gaps = if items <= 1 || block {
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
    if free != 0. && (!packed || free > 0. && grows || free < 0. && shrinks) && !floating && !block
    {
      return None;
    }
    let natural = contents.max(0.) + main;
    let same_height = (outer - natural).abs() < 0.01
      || self.slots[index]
        .style
        .sizing
        .as_ref()
        .is_some_and(|sizing| sizing.height.is_some())
        && outer == content_height(natural / self.scale, self.scale);
    let end_margin =
      if open_end && !trim_end && !cleared_empty && flags & Collapse::FIXED_END == 0 && same_height
      {
        pending
      } else {
        CollapsibleMarginSet::ZERO
      };
    let through = block
      && accepts.start
      && accepts.end
      && flags & (Collapse::START | Collapse::END) == Collapse::START | Collapse::END
      && main == 0.
      && outer == 0.
      && leading
      && !trim_start
      && !trim_end;
    if !perform {
      let width = if axis == taffy::RequestedAxis::Vertical {
        0.
      } else {
        width.max(cross)
      };
      return Some(LayoutOutput {
        top_margin: leading_margin,
        bottom_margin: end_margin,
        margins_can_collapse_through: through,
        ..LayoutOutput::from_outer_size(taffy::Size {
          width,
          height: outer,
        })
      });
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
    output.top_margin = leading_margin;
    output.bottom_margin = end_margin;
    output.margins_can_collapse_through = through;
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

  fn text_bands(
    &self,
    target: NodeId,
    content: [f32; 2],
    span: f32,
  ) -> Option<Rc<crate::FloatBands>> {
    let scale = self.scale;
    let mut floats = crate::FloatBands::default();
    let mut band = |[left, top, right, bottom]: [f32; 4], side: f32| {
      let sides = if side % 2. == 0. {
        [(right - content[0]).max(0.), 0.]
      } else {
        [0., (content[0] + span - left).max(0.)]
      };
      if sides != [0.; 2] && bottom > content[1] {
        let [top, bottom] = [top - content[1], bottom - content[1]];
        floats
          .rows
          .push([top, bottom, sides[0], sides[1]].map(|value| value / scale));
      }
    };
    for &PlacedFloat {
      rect: [left, top, right, bottom],
      side,
      text_start,
      source,
    } in &self.floats
    {
      let at = source
        .filter(|&(node, _)| node == index_of(target))
        .map_or(0, |(_, at)| at);
      let text_start = if at == 0 { top } else { text_start };
      let side_bit = if side % 2. == 0. { 1 } else { 2 };
      if bottom > content[1] {
        floats
          .clearance
          .push((at, (bottom - content[1]) / scale, side_bit));
      }
      let shape = (side >= 2.)
        .then(|| self.slots[(side / 2.) as usize - 1].style.outside.as_ref())
        .flatten();
      let Some(shape) = shape else {
        if bottom > text_start {
          band([left, top.max(text_start), right, bottom], side);
        }
        continue;
      };
      let size = [(right - left) / scale, (bottom - top) / scale];
      let end = side % 2. != 0.;
      for &[above, below, x] in shape.rows(size, end, 1. / scale).iter() {
        let x = left + x * scale;
        let [above, below] = [above, below].map(|y| top + y * scale);
        let (from, to) = if end { (x, right) } else { (left, x) };
        if below > text_start {
          band([from, above.max(text_start), to, below], side);
        }
      }
    }
    (!floats.clearance.is_empty()).then(|| Rc::new(floats))
  }

  /// Places a float with its margin box `size` at or below `y`, between `edges`, like CSS 2 9.5.1.
  fn place(
    &mut self,
    edges: [f32; 2],
    size: [f32; 2],
    mut y: f32,
    bits: u8,
    node: NodeId,
    (text_start, source): (f32, Option<(u32, u32)>),
  ) -> [f32; 2] {
    let right = bits & Flow::RIGHT != 0;
    let shape = match self.slots[usize::from(node)].style.outside {
      Some(_) => 2. * (usize::from(node) + 1) as f32,
      None => 0.,
    };
    self.shaped_floats |= shape > 0.;
    y = y.max(self.ceiling).max(self.cleared(bits));
    loop {
      let (room, low) = self.beside(edges, y, size[1]);
      if room[1] - room[0] >= size[0] - 0.01 || low == f32::INFINITY {
        let x = if right { room[1] - size[0] } else { room[0] };
        let rect = [x, y, x + size[0], y + size[1]];
        // An overflowing block can return to the space that a later float closed above an earlier edge.
        if (y > self.prune_below || y > text_start)
          && !self.shaped_floats
          && size[0] > 0.
          && let [first, _, ..] = self.floats.as_slice()
          && self
            .floats
            .iter()
            .all(|f| f.side == first.side && f.rect[2] > f.rect[0])
        {
          let prior_right = first.side != 0.;
          let end = |r: [f32; 4]| if prior_right { -r[0] } else { r[2] };
          let edge = self
            .floats
            .iter()
            .map(|f| end(f.rect))
            .fold(f32::NEG_INFINITY, f32::max);
          if right != prior_right || end(rect) > edge {
            let mut start = first.rect[1];
            let mut support: Option<&mut PlacedFloat> = None;
            for float in self.floats.iter_mut().take_while(|f| f.text_start < y) {
              if end(float.rect) == edge {
                if support.as_ref().is_none_or(|f| f.rect[3] <= float.rect[3]) {
                  support = Some(float);
                }
              } else if support.is_none() {
                start = start.max(float.rect[3]);
              }
            }
            if let Some(float) = support {
              float.rect[1] = float.rect[1].min(start);
            }
          }
        }
        self.floats.push(PlacedFloat {
          rect,
          side: f32::from(u8::from(right)) + shape,
          text_start: text_start.max(y),
          source,
        });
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
        if float.rect[1] < y + height.max(0.01) && float.rect[3] > y {
          let room = match float.side % 2. == 0. {
            true => [room[0].max(float.rect[2]), room[1]],
            false => [room[0], room[1].min(float.rect[0])],
          };
          (room, low.min(float.rect[3]))
        } else {
          (room, low)
        }
      })
  }

  /// The bottom of the floats that `bits` clears.
  fn cleared(&self, bits: u8) -> f32 {
    self.floats.iter().fold(f32::NEG_INFINITY, |bottom, float| {
      let side = if float.side % 2. == 0. {
        Flow::CLEAR_LEFT
      } else {
        Flow::CLEAR_RIGHT
      };
      if bits & side != 0 {
        bottom.max(float.rect[3])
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
      let mut output = LayoutOutput::from_outer_size(size);
      if let Some(block) = stand.block {
        [output.top_margin, output.bottom_margin] = block.edges;
        output.margins_can_collapse_through = block.through;
      }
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
    if self.slots[index].style.inline_atoms {
      use taffy::{MaybeMath, MaybeResolve, ResolveOrZero};
      let calc = |value, basis| crate::style::resolve_calc(value, basis);
      let own = self.slots[index].taffy();
      let mut line = inputs.available_space.width;
      taffy::compute_leaf_layout(inputs, own, calc, |_, available| {
        line = available.width;
        taffy::Size::ZERO
      });
      let room = line.into_option();
      let parent = taffy::Size {
        width: room,
        height: inputs.parent_size.height,
      };
      let perform = inputs.run_mode == RunMode::PerformLayout;
      // Recursive paragraphs use the same window scratch, so hold this paragraph's buffer until all children finish.
      let mut metrics = mem::take(&mut self.window.as_deref_mut().unwrap().atoms);
      metrics.clear();
      let system = self.window.as_ref().unwrap().text_system();
      let outer = system.has_floats().then(|| system.clone());
      let input = |known: taffy::Size<Option<f32>>, space, run, axis| LayoutInput {
        known_dimensions: known,
        known_dimensions_are_definite: known.map(|value| value.is_some()),
        parent_size: parent,
        available_space: taffy::Size {
          width: space,
          height: taffy::AvailableSpace::MaxContent,
        },
        run_mode: run,
        axis,
        sizing_mode: taffy::SizingMode::InherentSize,
        vertical_margins_are_collapsible: taffy::Line::FALSE,
      };
      let mut children = || {
        for at in 0..self.slots[index].children.len() {
          let child = self.slots[index].children[at];
          let slot = &mut self.slots[usize::from(child)];
          let cacheable = !self.exact
            && !self.active
            && !slot.style.spaced
            && slot.style.sizing.is_none()
            && slot.style.grid.is_none()
            && slot.style.turn.is_none()
            && slot.flow_state & HAS_FLOATS == 0
            && !slot.held
            && !slot.style.relative
            && slot.taffy().aspect_ratio.is_none();
          if cacheable
            && !slot.unlaid
            && room.is_some()
            && let Some(used) = slot.atom_sizes().and_then(|sizes| sizes.layout)
            && used.parent == parent
          {
            let full = input(
              used.known,
              line,
              RunMode::PerformLayout,
              taffy::RequestedAxis::Both,
            );
            // A probe can lay the child out again. Its final entry must still match the retained metrics.
            if slot
              .cache
              .get(&cache_input(slot.free, false, &full))
              .is_some()
            {
              metrics.push(used.metrics);
              if perform && slot.layout.order != at as u32 {
                let mut layout = slot.layout;
                layout.order = at as u32;
                self.set_unrounded_layout(child, &layout);
              }
              continue;
            }
          }
          let guesses = self.guesses;
          let own = slot.taffy();
          let margin = own.margin.resolve_or_zero(room, calc);
          let padding = own.padding.resolve_or_zero(room, calc);
          let border = own.border.resolve_or_zero(room, calc);
          let edges = (padding + border).sum_axes();
          let extra = if own.box_sizing == taffy::BoxSizing::ContentBox {
            edges.width
          } else {
            0.
          };
          let resolve = |len: taffy::Dimension| len.maybe_resolve(room, calc).maybe_add(extra);
          let mut width = resolve(own.size.width);
          let [min, max] = [own.min_size.width, own.max_size.width].map(|n| resolve(n.into()));
          let sides = margin.left + margin.right;
          let height = own
            .size
            .height
            .maybe_resolve(parent.height, calc)
            .maybe_add(if own.box_sizing == taffy::BoxSizing::ContentBox {
              edges.height
            } else {
              0.
            });
          let probe =
            |width, space, run, axis| input(taffy::Size { width, height }, space, run, axis);
          if width.is_none() {
            let probe_width = |tree: &mut Self, space| {
              let at = usize::from(space == taffy::AvailableSpace::MaxContent);
              let index = usize::from(child);
              if cacheable
                && let Some(saved) = tree.slots[index].atom_sizes().map(|sizes| sizes.widths[at])
                && !saved.is_nan()
              {
                return saved;
              }
              let guesses = tree.guesses;
              let width = tree
                .compute(
                  child,
                  probe(
                    None,
                    space,
                    RunMode::ComputeSize,
                    taffy::RequestedAxis::Horizontal,
                  ),
                  None,
                )
                .size
                .width;
              if cacheable && tree.guesses == guesses {
                tree.slots[index].keep_atom_sizes().widths[at] = width;
              }
              width
            };
            let natural = probe_width(
              self,
              if line == taffy::AvailableSpace::MinContent {
                line
              } else {
                taffy::AvailableSpace::MaxContent
              },
            );
            let available = room.map(|room| (room - sides).max(0.));
            width = Some(match available {
              Some(available) if natural > available => {
                available.max(probe_width(self, taffy::AvailableSpace::MinContent))
              }
              _ => natural,
            });
          }
          let width = width.map(|width| width.maybe_clamp(min, max).max(edges.width));
          if !perform
            && room.is_none()
            && inputs.axis == taffy::RequestedAxis::Horizontal
            && self.slots[usize::from(child)].style.sizing.is_none()
            && self.slots[usize::from(child)]
              .taffy()
              .aspect_ratio
              .is_none()
            && let Some(width) = width
          {
            metrics.push([(width + sides) / scale, 0., 0.]);
            continue;
          }
          let output = self.compute(
            child,
            probe(
              width,
              line,
              if room.is_some() || perform {
                RunMode::PerformLayout
              } else {
                RunMode::ComputeSize
              },
              taffy::RequestedAxis::Both,
            ),
            None,
          );
          let size = output.size;
          let mut baseline = output.baselines.first.unwrap_or(size.height);
          if self.slots[usize::from(child)]
            .taffy()
            .overflow
            .y
            .is_scroll_container()
          {
            baseline = baseline.clamp(0., size.height);
          }
          let metric = [
            (size.width + sides) / scale,
            (size.height + margin.top + margin.bottom) / scale,
            (baseline + margin.top) / scale,
          ];
          metrics.push(metric);
          if perform {
            let mut layout = Layout::with_order(at as u32);
            layout.size = size;
            layout.padding = padding;
            layout.border = border;
            layout.margin = margin;
            layout.location = self.slots[usize::from(child)].layout.location;
            if cacheable && room.is_some() && self.guesses == guesses {
              self.slots[usize::from(child)].keep_atom_sizes().layout = Some(AtomLayout {
                parent,
                known: taffy::Size { width, height },
                metrics: metric,
              });
            }
            self.set_unrounded_layout(child, &layout);
          }
        }
      };
      if let Some(system) = outer {
        system.beside(None, children);
      } else {
        children();
      }
      let window = self.window.as_deref_mut().unwrap();
      window.atoms = metrics;
      window.final_atoms = perform;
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
    if slot.children.is_empty() || slot.style.inline_atoms {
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
