use super::*;
use crate::{
  GridAxis, GridCell, GridItem, GridLine, GridStyle, GridTracks, Length, Track, TrackSize,
  geometry::to_layout_unit,
};
use taffy::{
  AvailableSpace as Space, MaybeMath, MaybeResolve, RequestedAxis, ResolveOrZero, SizingMode,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sizing {
  Fixed(f32),
  MinContent,
  MaxContent,
  Auto,
  Flex(f32),
  FitContent(f32),
}

pub(super) use Sizing::*;

pub(super) type Sized = (Sizing, Sizing);

// The first track and the span of an item, and its minimum, min-content and max-content contributions.
type Contribution = (usize, usize, [f32; 3]);

/// What a grid keeps from its last layouts.
#[derive(Default)]
pub(super) struct GridState {
  // The style, the explicit counts, the template tracks with their repetitions, and the item cells that `cells`
  // were placed for.
  placed: Option<Rc<GridStyle>>,
  explicit: [usize; 2],
  expanded: [usize; 2],
  key: Vec<(u32, GridCell)>,
  // The line names that a subgrid axis took from its parent.
  names: [Vec<(u32, usize)>; 2],
  cells: Vec<[usize; 4]>,
  count: [usize; 2],
  // The row of the grid of each row of a table.
  rows: Vec<usize>,
  // What the parent grid gave each subgrid axis for the last layout. The cache of the box holds only layouts with it.
  inherited: [Option<Inherited>; 2],
  pub(super) tracks: Rc<GridTracks>,
  // For each item of a table: its node, its min-content and max-content widths, and a width, a block, its height
  // and its baseline there, or NaN.
  notes: Vec<(u32, [f32; 6])>,
  // The widths of the columns of a table and the heights of its rows without free height in its last layout, or none
  // after a layout that guessed.
  heights: [Vec<f32>; 2],
}

impl GridState {
  // Takes the new slots of the items after `Tree::compact`, since a kept layout doesn't write them again.
  pub(super) fn remap(&mut self, moved: &[u32]) {
    let node = |at: &mut u32| *at = moved.get(*at as usize).copied().unwrap_or(NONE);
    self.key.iter_mut().for_each(|(at, _)| node(at));
    self.notes.iter_mut().for_each(|(at, _)| node(at));
    let areas = &mut Rc::make_mut(&mut self.tracks).areas;
    areas.iter_mut().for_each(|(at, _)| node(at));
    areas.retain(|&(at, _)| at != NONE);
    areas.sort_unstable_by_key(|&(at, _)| at);
  }
}

// The rows of a table that a leaf stands for.
fn stand_in(slots: &[Slot], node: usize) -> Option<&crate::TableRun> {
  let slot = &slots[node];
  (slot.state.as_ref())
    .filter(|_| matches!(slot.kind, Kind::Measured))?
    .downcast_ref::<crate::StandIn>()?
    .table
    .as_deref()
}

impl Tree {
  /// What a table kept of a cell in its last layout, in layout units: the min-content and max-content widths of the
  /// cell, a width and an area, its height and baseline there, and the height of its row without free height. `at` is
  /// the row of the table and the column of the cell. The search starts at item `from` and moves it past the cell.
  pub fn table_note(
    &self,
    table: NodeKey,
    cell: NodeKey,
    at: [usize; 2],
    from: &mut usize,
  ) -> Option<[f32; 7]> {
    let state = self.slots[self.index(table)? as usize]
      .cold
      .as_ref()?
      .grid
      .as_deref()?;
    let node = self.index(cell)?;
    if !self.slots[node as usize].noted {
      return None;
    }
    // Warning: a note of an item that is no cell now is stale, so the cell must be the item of its last layout.
    let item = *from + (state.key.get(*from..)?.iter()).position(|item| item.0 == node)?;
    *from = item + 1;
    // Warning: a slot can hold another cell than in the last layout, so the cell must be where that layout had it.
    let [column, row, ..] = *state.cells.get(item)?;
    if state.notes.get(item)?.0 != node
      || [state.rows.get(at[0]).copied(), Some(at[1])] != [Some(row), Some(column)]
    {
      return None;
    }
    let [area, height] = [state.heights[0].get(column)?, state.heights[1].get(row)?];
    let [min, max, width, _, own, baseline] = state.notes[item].1;
    Some([min, max, width, *area, own, baseline, *height])
  }
}

// The content sizes that a table keeps for its item `i`. A change in the item makes them stale.
fn noted(slots: &mut [Slot], table: usize, i: usize, node: usize) -> &mut [f32; 6] {
  let fresh = mem::replace(&mut slots[node].noted, true);
  let notes = &mut slots[table].cold_mut().grid.get_or_insert_default().notes;
  if notes.len() <= i {
    notes.resize(i + 1, (u32::MAX, [f32::NAN; 6]));
  }
  if !fresh || notes[i].0 != node as u32 {
    notes[i] = (node as u32, [f32::NAN; 6]);
  }
  &mut notes[i].1
}

// The tracks of the area of a subgrid axis, the gap of the parent, its line names in the area from the first line of
// the area, and whether the parent goes right to left.
#[derive(Default, PartialEq)]
struct Inherited {
  sizes: Vec<f32>,
  gap: f32,
  names: Vec<(u32, usize)>,
  rtl: bool,
  baselines: Vec<f32>,
}

// What a parent grid gives a subgrid axis for a pass that sizes its tracks: the count of tracks of the area, their
// sizes when the parent has them, its gap, its line names and the first line of the area.
#[derive(Clone, Copy)]
pub(super) struct Share<'a> {
  count: usize,
  sizes: Option<&'a [f32]>,
  gap: f32,
  names: &'a [(u32, usize)],
  // The names of the areas of the parent, in pairs.
  areas: &'a [(u32, u16)],
  first: usize,
  rtl: bool,
  // For the rows of the area, the place of the first and of the last baseline that the items of the parent share.
  baselines: &'a [f32],
}

impl Share<'_> {
  // The line names in the area, from its first line. Like Chrome, an area of the parent gives its names at the lines
  // of its part in the area, and none when it is outside.
  fn names(&self) -> impl Iterator<Item = (u32, usize)> + Clone + '_ {
    let (first, last) = (self.first, self.first + self.count);
    let lines = (self.names.iter())
      .filter(move |line| (first..=last).contains(&line.1))
      .filter(|line| !self.areas.iter().any(|area| area.0 == line.0))
      .map(move |&(name, line)| (name, line - first));
    let areas = (self.areas.as_chunks::<2>().0.iter())
      .map(|pair| pair.map(|(name, line)| (name, usize::from(line))))
      .filter(move |[start, end]| start.1 < last && end.1 > first)
      .flat_map(move |[start, end]| {
        [
          (start.0, start.1.max(first) - first),
          (end.0, end.1.min(last) - first),
        ]
      });
    lines.chain(areas)
  }
}

// A pass of a subgrid for the track sizing of its parent: the subgrid places its items and adds their contributions
// to the tracks of `axis`, from its first track, with its margin, border and padding at its ends and half of the
// difference of the gaps at the other lines.
pub(super) struct Up<'a> {
  axis: usize,
  shared: [Option<Share<'a>>; 2],
  out: &'a mut Vec<Contribution>,
  // The contributions in `out` of items that align on a baseline, with their row (twice the row, plus one for the
  // last baseline) and their baseline from the edge of the row of the parent.
  baselines: &'a mut Vec<(usize, usize, f32)>,
}

#[derive(Clone, Copy)]
pub(super) struct Item {
  node: usize,
  // Where the margin box goes in the free space of its area, or `None` when it stretches.
  align: [Option<f32>; 2],
  // The item aligns on its first or last baseline in its row.
  baseline: Option<bool>,
  flags: u8,
  subgrid: [bool; 2],
  // No preferred width or height.
  auto: [bool; 2],
  ratio: bool,
  // A leaf that stands for rows of a table, see `stand_in`.
  run: bool,
}

/// The vectors of one grid layout, kept between layouts.
#[derive(Default)]
pub(super) struct Scratch {
  children: Vec<NodeId>,
  definitions: [Vec<Sized>; 2],
  names: [Vec<(u32, usize)>; 2],
  inherited: [Vec<f32>; 2],
  pub(super) items: Vec<Item>,
  placed: Vec<([Option<usize>; 2], [usize; 2])>,
  at: Vec<[usize; 2]>,
  occupied: Vec<Vec<bool>>,
  lanes: Vec<usize>,
  cells: Vec<[usize; 4]>,
  rows: Vec<usize>,
  used: Vec<bool>,
  remap: [Vec<usize>; 2],
  columns: Vec<Option<f32>>,
  percents: Vec<f32>,
  boxes: Vec<[f32; 4]>,
  shims: Vec<f32>,
  aligned: Vec<(usize, usize, f32)>,
  tallest: Vec<f32>,
  lent: Vec<(usize, usize, f32)>,
  targets: Vec<f32>,
  contributions: Vec<Contribution>,
  lines: [Vec<f32>; 2],
  sizes: [Vec<f32>; 2],
  tracks: Tracks,
}

// A length in device pixels. Percentages need a basis.
fn resolve(length: Length, basis: Option<f32>, scale: f32, bounds: &[crate::Bound]) -> Option<f32> {
  match length {
    Length::Auto => None,
    Length::Px(value) => Some(to_layout_unit(value.0, scale)),
    Length::Fraction(share) => Some(share * basis?),
    Length::Calc(share, offset) => Some(share * basis? + to_layout_unit(offset.0, scale)),
    Length::Bound(index) => Some(bounds.get(usize::from(index))?.resolve(basis?)),
  }
}

// The inputs of a layout of a child with its inherent size.
pub(super) fn input(
  known: taffy::Size<Option<f32>>,
  parent: taffy::Size<Option<f32>>,
  available: taffy::Size<Space>,
  run_mode: RunMode,
  axis: RequestedAxis,
) -> LayoutInput {
  LayoutInput {
    known_dimensions: known,
    known_dimensions_are_definite: taffy::Size {
      width: true,
      height: true,
    },
    parent_size: parent,
    available_space: available,
    sizing_mode: SizingMode::InherentSize,
    axis,
    run_mode,
    vertical_margins_are_collapsible: taffy::Line::FALSE,
  }
}

// A track in device pixels. A length that needs a definite size it doesn't have is `auto`.
pub(super) fn sizing(
  track: Track,
  base: Option<f32>,
  scale: f32,
  bounds: &[crate::Bound],
) -> Sized {
  let length = |value| resolve(value, base, scale, bounds);
  let size = |size: TrackSize| match size {
    TrackSize::Length(value) => length(value).map_or(Auto, |size| Fixed(size.max(0.))),
    TrackSize::MinContent => MinContent,
    TrackSize::MaxContent => MaxContent,
    TrackSize::Auto => Auto,
    TrackSize::Fr(factor) if factor.is_finite() && factor >= 0. => Flex(factor),
    TrackSize::Fr(_) => Auto,
    TrackSize::FitContent(limit) => {
      length(limit).map_or(MaxContent, |limit| FitContent(limit.max(0.)))
    }
  };
  let min = match track.min {
    TrackSize::Fr(_) | TrackSize::FitContent(_) => Auto,
    min => size(min),
  };
  match (min, size(track.max)) {
    (Fixed(min), Fixed(max)) if max < min => (Fixed(min), Fixed(min)),
    pair => pair,
  }
}

// The tracks of an axis in its definite size, where the automatic repetitions fill it, and their line names.
// Returns the repeated tracks of `auto-fit`.
#[allow(clippy::too_many_arguments)]
pub(super) fn expand(
  axis: &GridAxis,
  base: Option<f32>,
  // The room that the repetitions fill, and whether it is a minimum, which the last repetition may pass.
  room: Option<(f32, bool)>,
  gap: f32,
  scale: f32,
  bounds: &[crate::Bound],
  list: &mut Vec<Sized>,
  names: &mut Vec<(u32, usize)>,
) -> Option<(usize, usize)> {
  let sizing = |track| sizing(track, base, scale, bounds);
  list.extend(axis.tracks.iter().take(4096).map(|&track| sizing(track)));
  names.extend((axis.names.iter()).map(|&(name, line)| (name, usize::from(line))));
  let repeat = axis
    .repeat
    .as_deref()
    .filter(|repeat| !repeat.tracks.is_empty())?;
  let size = |(min, max): Sized| match (min, max) {
    (Fixed(min), Fixed(max)) => max.max(min),
    (_, Fixed(size)) | (Fixed(size), _) => size,
    _ => 0.,
  };
  let len = repeat.tracks.len();
  let one = (repeat.tracks.iter())
    .map(|&track| size(sizing(track)))
    .sum::<f32>()
    + len as f32 * gap;
  let rest = list.iter().map(|&track| size(track)).sum::<f32>() + list.len() as f32 * gap;
  let count = room
    .filter(|_| one > 0.)
    .map_or(1., |(space, least)| {
      let count = (space + gap - rest) / one;
      if least { count.ceil() } else { count.floor() }
    })
    .max(1.) as usize;
  let count = count.min(4096usize.saturating_sub(list.len()) / len);
  let at = usize::from(repeat.at).min(list.len());
  let before = usize::from(repeat.before).min(names.len());
  for name in &mut names[before..] {
    name.1 += len * count;
  }
  for at in (0..count).map(|repeat| at + repeat * len) {
    names.extend((repeat.names.iter()).map(|&(name, line)| (name, at + usize::from(line))));
  }
  list.splice(
    at..at,
    (0..count).flat_map(|_| repeat.tracks.iter().map(|&track| sizing(track))),
  );
  repeat.fit.then_some((at, len * count))
}

// The first line and the span of an item in an axis. `names` is sorted.
pub(super) fn placement(
  lines: [GridLine; 2],
  names: &[(u32, usize)],
  explicit: usize,
) -> (Option<usize>, usize) {
  let found = |name: u32| {
    let start = names.partition_point(|line| line.0 < name);
    &names[start..start + names[start..].partition_point(|line| line.0 == name)]
  };
  // A line, or a span and its name.
  let side = |line: GridLine| -> (Option<isize>, usize, Option<u32>) {
    match line {
      GridLine::Auto | GridLine::Line(0) => (None, 0, None),
      GridLine::Line(n) if n > 0 => (Some(isize::from(n) - 1), 0, None),
      GridLine::Line(n) => (Some(explicit as isize + 1 + isize::from(n)), 0, None),
      GridLine::Span(n) => (None, usize::from(n).clamp(1, 4096), None),
      GridLine::SpanName(name, n) => (None, usize::from(n).clamp(1, 4096), Some(name)),
      // As in Chrome, the lines after the explicit grid have every name that is missing.
      GridLine::Name { name, area, nth: 0 } => {
        let first = found(area).first().or(found(name).first());
        (
          Some(first.map_or(explicit as isize + 1, |line| line.1 as isize)),
          0,
          None,
        )
      }
      GridLine::Name { name, nth, .. } => {
        let lines = found(name);
        let count = lines.len() as isize;
        let at = match nth > 0 {
          true => isize::from(nth) - 1,
          false => count + isize::from(nth),
        };
        let line = match usize::try_from(at).ok().and_then(|at| lines.get(at)) {
          Some(line) => line.1 as isize,
          None if at < 0 => at,
          None => explicit as isize + 1 + at - count,
        };
        (Some(line), 0, None)
      }
    }
  };
  let (start, end) = (side(lines[0]), side(lines[1]));
  let [first, last] = [start.0, end.0].map(|line| line.map(|line| line.clamp(0, 4095) as usize));
  let (line, span) = match (first, last) {
    (Some(first), Some(last)) => (Some(first.min(last)), first.abs_diff(last).max(1)),
    (Some(first), None) => (
      Some(first),
      end.2.map_or(end.1.max(1), |name| {
        let lines = found(name);
        let after = &lines[lines.partition_point(|line| line.1 <= first)..];
        after.get(end.1 - 1).map_or_else(
          || explicit.max(first) - first + end.1 - after.len(),
          |line| line.1 - first,
        )
      }),
    ),
    (None, Some(last)) => {
      let span = start.2.map_or(start.1.max(1), |name| {
        let lines = found(name);
        let before = lines.partition_point(|line| line.1 < last);
        before
          .checked_sub(start.1)
          .map_or(last.max(1), |at| last - lines[at].1)
      });
      (Some(last.saturating_sub(span)), span.min(last).max(1))
    }
    // Like Chrome, a span to a name places an item without lines in one track.
    (None, None) if start.2.or(end.2).is_some() => (None, 1),
    (None, None) => (None, if start.1 > 0 { start.1 } else { end.1.max(1) }),
  };
  (line, span.clamp(1, 4096 - line.unwrap_or(0)))
}

// The sizes of the tracks of an axis from the contributions of the items.
#[allow(clippy::too_many_arguments)]
pub(super) fn size<'a>(
  tracks: &[Sized],
  items: &[Contribution],
  gap: f32,
  available: Option<f32>,
  stretch: bool,
  table: bool,
  // Like Chrome, rows of an auto height are laid out, not sized under a content constraint, so their auto
  // minimums take the minimum contributions of the items.
  rows: bool,
  scratch: &'a mut Tracks,
) -> &'a [f32] {
  let Tracks {
    base,
    limit,
    growable,
    planned,
    order,
    targets,
    weights,
    caps,
    incurred,
    open,
    inflexible,
  } = scratch;
  let count = tracks.len();
  if rows
    && available.is_none()
    && tracks.iter().all(|track| *track == (Auto, Auto))
    && items
      .iter()
      .all(|&(_, span, [least, min, max])| span == 1 && least == min && min == max)
  {
    base.clear();
    base.resize(count, 0.);
    for &(row, _, [height, ..]) in items {
      if let Some(size) = base.get_mut(row)
        && height > 1e-3
      {
        *size = size.max(height);
      }
    }
    return base;
  }
  let gaps = |span: usize| span.saturating_sub(1) as f32 * gap;
  let (min, max) = (|i: usize| tracks[i].0, |i: usize| tracks[i].1);
  let factor = |i: usize| match max(i) {
    Flex(factor) => Some(factor),
    _ => None,
  };
  base.clear();
  base.extend((0..count).map(|i| match min(i) {
    Fixed(size) => size,
    _ => 0.,
  }));
  limit.clear();
  limit.extend((0..count).map(|i| match max(i) {
    Fixed(size) => size.max(base[i]),
    _ => f32::INFINITY,
  }));
  let crosses =
    |&(start, span, _): &Contribution| (start..start + span).any(|i| factor(i).is_some());
  let group = |item: &Contribution| {
    if crosses(item) { usize::MAX } else { item.1 }
  };
  order.clear();
  order.extend((0..items.len()).filter(|&k| items[k].1 > 0 && items[k].0 + items[k].1 <= count));
  order.sort_by_key(|&k| group(&items[k]));
  growable.clear();
  growable.resize(count, false);
  planned.clear();
  planned.resize(count, None);
  for chunk in order.chunk_by(|&a, &b| group(&items[a]) == group(&items[b])) {
    let flexible = group(&items[chunk[0]]) == usize::MAX;
    for step in 0..6 {
      if step == 3 {
        for (limit, base) in limit.iter_mut().zip(base.iter()) {
          *limit = limit.max(*base);
        }
        growable.fill(false);
        continue;
      }
      if flexible && step > 3 {
        break;
      }
      let growing = step > 3;
      let current = |i: usize| {
        if growing && limit[i].is_finite() {
          limit[i]
        } else {
          base[i]
        }
      };
      let cap = |i: usize| match (growing, max(i)) {
        (true, _) if limit[i].is_finite() && !growable[i] => 0.,
        (true, FitContent(size)) => (size - current(i)).max(0.),
        (true, _) => f32::INFINITY,
        (false, FitContent(size)) => (limit[i].min(size) - base[i]).max(0.),
        (false, _) => (limit[i] - base[i]).max(0.),
      };
      let beyond = |i: usize| match (growing, step) {
        (true, _) => !matches!(max(i), FitContent(_)),
        (false, 2) => matches!(max(i), MaxContent | Auto | FitContent(_)),
        _ => matches!(max(i), MinContent | MaxContent | Auto | FitContent(_)),
      };
      planned.fill(None);
      for &(start, span, contribution) in chunk.iter().map(|&k| &items[k]) {
        targets.clear();
        targets.extend((start..start + span).filter(|&i| {
          (!flexible || factor(i).is_some())
            && match step {
              0 => matches!(min(i), MinContent | MaxContent | Auto),
              1 => matches!(min(i), MinContent | MaxContent),
              2 => min(i) == MaxContent || available.is_none() && !rows && min(i) == Auto,
              4 => {
                matches!(max(i), MinContent | MaxContent | Auto | FitContent(_))
              }
              _ => matches!(max(i), MaxContent | Auto | FitContent(_)),
            }
        }));
        if targets.is_empty() {
          continue;
        }
        let value = match step {
          0 if available.is_none() && !rows => contribution[2]
            .min(
              (start..start + span)
                .map(|i| match max(i) {
                  Fixed(size) | FitContent(size) => size,
                  _ => f32::INFINITY,
                })
                .sum::<f32>()
                + gaps(span),
            )
            .max(contribution[0]),
          0 => contribution[0],
          1 | 4 => contribution[1],
          _ => contribution[2],
        };
        let mut space = value - (start..start + span).map(current).sum::<f32>() - gaps(span);
        if let [i] = targets[..]
          && !flexible
        {
          let first = if space > 1e-3 { space.min(cap(i)) } else { 0. };
          let rest = space - first;
          let incurred = if (beyond(i) || !growing) && rest > 1e-3 {
            first + rest
          } else {
            first
          };
          planned[i] = Some(planned[i].unwrap_or(0.).max(incurred));
          continue;
        }
        weights.clear();
        weights.extend(targets.iter().map(|&i| factor(i).unwrap_or(1.)));
        let uniform = weights.iter().sum::<f32>() <= 0.;
        caps.clear();
        caps.extend(targets.iter().map(|&i| cap(i)));
        incurred.clear();
        incurred.resize(targets.len(), 0f32);
        for pass in 0..2 {
          if pass == 1 {
            let any = targets.iter().any(|&i| beyond(i));
            for ((cap, &i), incurred) in caps.iter_mut().zip(targets.iter()).zip(incurred.iter()) {
              *cap = if beyond(i) || !any && !growing {
                f32::INFINITY
              } else {
                *incurred
              };
            }
          }
          let weight = |k: usize| if uniform { 1. } else { weights[k] };
          for _ in 0..=targets.len() {
            open.clear();
            open.extend((0..targets.len()).filter(|&k| incurred[k] < caps[k]));
            let total: f32 = open.iter().map(|&k| weight(k)).sum();
            if space <= 1e-3 || total <= 0. {
              break;
            }
            let share = space / total;
            for &k in open.iter() {
              let add = (share * weight(k)).min(caps[k] - incurred[k]);
              incurred[k] += add;
              space -= add;
            }
          }
        }
        for (&i, &incurred) in targets.iter().zip(incurred.iter()) {
          planned[i] = Some(planned[i].unwrap_or(0.).max(incurred));
        }
      }
      for (i, &planned) in planned.iter().enumerate() {
        let Some(planned) = planned else { continue };
        if !growing {
          base[i] += planned;
        } else if limit[i].is_finite() {
          limit[i] += planned;
        } else {
          limit[i] = base[i] + planned;
          growable[i] = step == 4;
        }
      }
    }
  }
  for (i, limit) in limit.iter_mut().enumerate() {
    if !limit.is_finite() {
      *limit = base[i];
    }
    if let FitContent(size) = max(i) {
      *limit = limit.min(size);
    }
    *limit = limit.max(base[i]);
  }
  if let Some(space) = available
    && table
  {
    let mut free = space - base.iter().sum::<f32>() - gaps(count);
    // Like Chrome, columns with a width grow to it before the others grow past their min-content width.
    for sized in [true, false] {
      let grows = |i: &usize| matches!(max(*i), Fixed(_)) == sized;
      let room: f32 = (0..count).filter(grows).map(|i| limit[i] - base[i]).sum();
      if free > 0. && room > 0. {
        let share = (free / room).min(1.);
        for i in (0..count).filter(grows) {
          let add = (limit[i] - base[i]) * share;
          base[i] += add;
          free -= add;
        }
      }
    }
  } else if let Some(space) = available {
    let mut free = space - base.iter().sum::<f32>() - gaps(count);
    for _ in 0..=count {
      open.clear();
      open.extend((0..count).filter(|&i| base[i] < limit[i]));
      if open.is_empty() || free <= 1e-3 {
        break;
      }
      let share = free / open.len() as f32;
      for &i in open.iter() {
        let add = share.min(limit[i] - base[i]);
        base[i] += add;
        free -= add;
      }
    }
  } else {
    base.clone_from(limit);
  }
  inflexible.clear();
  inflexible.resize(count, false);
  let mut find = |range: std::ops::Range<usize>, space: f32| {
    inflexible.fill(false);
    for _ in 0..=range.len() {
      let mut leftover = space - gaps(range.len());
      let mut factors = 0.;
      for i in range.clone() {
        match factor(i) {
          Some(factor) if !inflexible[i] => factors += factor,
          _ => leftover -= base[i],
        }
      }
      let size = leftover / f32::max(factors, 1.);
      let mut restart = false;
      for i in range.clone() {
        if factor(i).is_some_and(|factor| !inflexible[i] && size * factor < base[i]) {
          inflexible[i] = true;
          restart = true;
        }
      }
      if !restart {
        return size.max(0.);
      }
    }
    0.
  };
  let fraction = match available {
    Some(space) if space - base.iter().sum::<f32>() - gaps(count) > 0. => find(0..count, space),
    Some(_) => 0.,
    None => {
      let mut fraction = (0..count)
        .filter_map(|i| factor(i).map(|factor| base[i] / factor.max(1.)))
        .fold(0., f32::max);
      for &(start, span, contribution) in order
        .iter()
        .map(|&k| &items[k])
        .filter(|item| crosses(item))
      {
        fraction = fraction.max(find(start..start + span, contribution[2]));
      }
      fraction
    }
  };
  for (i, base) in base.iter_mut().enumerate() {
    if let Some(factor) = factor(i) {
      *base = base.max(fraction * factor);
    }
  }
  if stretch && let Some(space) = available {
    let free = space - base.iter().sum::<f32>() - gaps(count);
    let automatic = (0..count).filter(|&i| max(i) == Auto);
    let (number, total) = automatic
      .clone()
      .fold((0, 0.), |(number, total), i| (number + 1, total + base[i]));
    if free > 0. {
      for i in automatic {
        base[i] += if table && total > 0. {
          free * base[i] / total
        } else {
          free / number as f32
        };
      }
    }
  }
  base
}

/// The columns of the cells of a table, row by row.
#[derive(Default)]
pub struct Slots {
  // The columns that cells of rows above take, and the row after these cells.
  taken: Vec<[usize; 3]>,
  fresh: Vec<[usize; 3]>,
  row: usize,
  next: usize,
  column: usize,
  // Cells start in the columns before `dense` and in `starts`.
  dense: usize,
  starts: Vec<usize>,
}

impl Slots {
  /// The first column of a cell of `columns` and `rows` in `row`, where rows only grow.
  pub fn place(&mut self, row: usize, columns: usize, rows: usize) -> usize {
    if row != self.row {
      self.taken.retain(|run| run[2] > row);
      for run in self.fresh.drain(..).filter(|run| run[2] > row) {
        let at = self.taken.partition_point(|taken| taken[0] < run[0]);
        self.taken.insert(at, run);
      }
      (self.row, self.next, self.column) = (row, 0, 0);
    }
    while let Some(run) = self
      .taken
      .get(self.next)
      .filter(|run| run[0] <= self.column)
    {
      self.column = self.column.max(run[1]);
      self.next += 1;
    }
    let column = self.column;
    self.column += columns;
    if rows > 1 {
      self.fresh.push([column, self.column, row + rows]);
    }
    if column == self.dense {
      self.dense += 1;
    } else if column > self.dense
      && let Err(at) = self.starts.binary_search(&column)
    {
      self.starts.insert(at, column);
    }
    column
  }

  /// Like Chrome, columns past `kept` where no cell starts are no columns of their own: the column of each column.
  pub fn merge(mut self, kept: usize) -> impl Fn(usize) -> usize {
    let kept = kept.max(self.dense);
    self.starts.retain(|&start| start >= kept);
    move |column| column.min(kept) + self.starts.partition_point(|&start| start < column)
  }
}

// The vectors of one track sizing, kept between layouts.
#[derive(Default)]
pub(super) struct Tracks {
  base: Vec<f32>,
  limit: Vec<f32>,
  growable: Vec<bool>,
  planned: Vec<Option<f32>>,
  order: Vec<usize>,
  targets: Vec<usize>,
  weights: Vec<f32>,
  caps: Vec<f32>,
  incurred: Vec<f32>,
  open: Vec<usize>,
  inflexible: Vec<bool>,
}

impl LayoutTree<'_> {
  // The margin box width of a child for a content size, with margins of percentages of `basis`.
  fn outer_width(&mut self, child: usize, space: Space, basis: Option<f32>) -> f32 {
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let width = self
      .compute_child_layout(
        NodeId::from(child),
        input(
          taffy::Size::NONE,
          taffy::Size {
            width: basis,
            height: None,
          },
          taffy::Size {
            width: space,
            height: Space::MaxContent,
          },
          RunMode::ComputeSize,
          RequestedAxis::Horizontal,
        ),
      )
      .size
      .width;
    let margin = self.slots[child]
      .taffy()
      .margin
      .resolve_or_zero(basis, calc);
    width + margin.left + margin.right
  }

  // The bottom of the in-flow boxes of a table cell in its last layout, below its border and padding, without its
  // lift.
  fn content_bottom(&self, child: usize, basis: f32) -> f32 {
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let slot = &self.slots[child];
    let lift = slot.cold.as_ref().map_or(0., |cold| cold.lift);
    let taffy = slot.taffy();
    let top = taffy.padding.top.resolve_or_zero(Some(basis), calc)
      + taffy.border.top.resolve_or_zero(Some(basis), calc);
    (slot.children.iter())
      .map(|&kid| &self.slots[usize::from(kid)])
      .filter(|kid| kid.taffy().position != taffy::Position::Absolute)
      .map(|kid| kid.layout.location.y - lift + kid.layout.size.height + kid.layout.margin.bottom)
      .fold(top, f32::max)
  }

  // The margin box height of a child with a border box width, or else in the width of a block.
  fn outer_height(&mut self, child: usize, width: Option<f32>, block: f32) -> f32 {
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let margin = (self.slots[child].taffy().margin).resolve_or_zero(Some(block), calc);
    let space = width.unwrap_or(block - margin.left - margin.right).max(0.);
    let height = self
      .compute_child_layout(
        NodeId::from(child),
        input(
          taffy::Size {
            width,
            height: None,
          },
          taffy::Size {
            width: Some(block),
            height: None,
          },
          taffy::Size {
            width: Space::Definite(space),
            height: Space::MaxContent,
          },
          RunMode::ComputeSize,
          RequestedAxis::Vertical,
        ),
      )
      .size
      .height;
    height + margin.top + margin.bottom
  }

  // The minimum contribution of an item without a preferred size: the outer size of its min size, or of 0 for a
  // scroll container. Other items contribute their min-content size.
  fn least(&self, child: usize, axis: usize, basis: f32) -> Option<f32> {
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let slot = &self.slots[child];
    let (style, taffy) = (&slot.style, slot.taffy());
    let pick = |size: Size<Length>| if axis == 0 { size.width } else { size.height };
    let keyword = (style.sizing.as_deref())
      .is_some_and(|sizing| [sizing.width.is_some(), sizing.height.is_some()][axis]);
    // A percentage depends on the track, so it counts as `auto` here.
    if matches!(pick(style.size), Length::Px(_)) || keyword {
      return None;
    }
    let overflow = [style.overflow.x, style.overflow.y][axis];
    let size = match pick(style.min_size) {
      Length::Px(value) => to_layout_unit(value.0, self.scale),
      // Like Chrome, content keywords act as `auto` in columns and as 0 in rows.
      Length::Auto if axis == 1 && style.grid_cell().flags & GridItem::CONTENT_MIN_HEIGHT != 0 => {
        0.
      }
      Length::Auto if matches!(overflow, Overflow::Visible | Overflow::Clip) => return None,
      _ => 0.,
    };
    let margin = taffy.margin.resolve_or_zero(Some(basis), calc);
    let edges = taffy.padding.resolve_or_zero(Some(basis), calc)
      + taffy.border.resolve_or_zero(Some(basis), calc);
    let [margins, sides] = match axis {
      0 => [margin.left + margin.right, edges.left + edges.right],
      _ => [margin.top + margin.bottom, edges.top + edges.bottom],
    };
    Some(size.max(sides) + margins)
  }

  // Gives a subgrid the tracks of its area and the line names in it. A layout from before them doesn't hold.
  fn inherit(&mut self, child: usize, axis: usize, share: Share<'_>) {
    let sizes = share.sizes.unwrap_or_default();
    let names = share.names();
    let slot = &mut self.slots[child];
    let state = slot.cold_mut().grid.get_or_insert_default();
    let same = state.inherited[axis].as_ref().is_some_and(|old| {
      old.sizes[..] == *sizes
        && old.gap == share.gap
        && old.rtl == share.rtl
        && old.baselines[..] == *share.baselines
        && old.names.iter().copied().eq(names.clone())
    });
    if !same {
      state.inherited[axis] = Some(Inherited {
        sizes: sizes.to_vec(),
        gap: share.gap,
        names: names.collect(),
        rtl: share.rtl,
        baselines: share.baselines.to_vec(),
      });
      slot.cache.clear();
      // Warning: the items can move inside a subgrid that stays, so prepaint must visit it.
      if !self.exact {
        changed(self.slots, child);
      }
    }
  }

  /// Lays out a box with a [`GridStyle`]: its tracks from the contributions of its items, and the items in their
  /// grid areas.
  // Moves the in-flow content of a table cell down by `lift`, to the baseline of its row.
  fn lift(&mut self, cell: usize, lift: f32) {
    let old = self.slots[cell].cold.as_ref().map_or(0., |cold| cold.lift);
    if lift == old {
      return;
    }
    self.slots[cell].cold_mut().lift = lift;
    self.slots[cell].cache.clear();
    for at in 0..self.slots[cell].children.len() {
      let kid = usize::from(self.slots[cell].children[at]);
      if self.slots[kid].taffy().position != taffy::Position::Absolute {
        self.slots[kid].layout.location.y += lift - old;
        changed(self.slots, kid);
      }
    }
  }

  pub(super) fn grid(&mut self, node: NodeId, inputs: LayoutInput) -> LayoutOutput {
    // A grid in an item of this grid takes other vectors.
    let mut scratch = self.grids.pop().unwrap_or_default();
    let output = self.lay_out_grid(node, inputs, &mut scratch, None);
    // After a large grid, a small one gives the memory back. The vectors grow with the items.
    if scratch.items.capacity() > 1024 && scratch.items.len() * 8 < scratch.items.capacity() {
      scratch = Scratch::default();
    }
    self.grids.push(scratch);
    output
  }

  fn lay_out_grid(
    &mut self,
    node: NodeId,
    inputs: LayoutInput,
    scratch: &mut Scratch,
    mut up: Option<Up<'_>>,
  ) -> LayoutOutput {
    let Scratch {
      children,
      definitions,
      names,
      inherited,
      items,
      placed,
      at: at_of,
      occupied,
      lanes,
      cells,
      rows: row_lanes,
      used,
      remap,
      columns,
      percents,
      boxes,
      shims,
      aligned,
      tallest,
      lent,
      targets,
      contributions,
      lines,
      sizes,
      tracks: scratch_tracks,
    } = scratch;
    let index = usize::from(node);
    let scale = self.scale;
    let calc = |value, basis| crate::style::resolve_calc(value, basis);
    let styled = self.slots[index].style.clone();
    let grid = styled.grid.clone().unwrap();
    let table = grid.table.as_deref();
    let length = |value: Length, basis: Option<f32>| resolve(value, basis, scale, &styled.scaled);
    let style = self.slots[index].taffy();
    let parent_size = inputs.parent_size;
    let padding = style.padding.resolve_or_zero(parent_size.width, calc);
    let border = style.border.resolve_or_zero(parent_size.width, calc);
    let margin = style.margin.resolve_or_zero(parent_size.width, calc);
    let edges = (padding + border).sum_axes();
    let (ratio, adjust) = (style.aspect_ratio, super::adjust(style, parent_size.width));
    let [min, max] = [style.min_size, style.max_size].map(|size| {
      (size.maybe_resolve(parent_size, calc))
        .maybe_apply_aspect_ratio(ratio)
        .maybe_add(adjust)
    });
    let mut preferred = match inputs.sizing_mode {
      SizingMode::InherentSize => (style.size.maybe_resolve(parent_size, calc))
        .maybe_apply_aspect_ratio(ratio)
        .maybe_add(adjust),
      SizingMode::ContentSize => taffy::Size::NONE,
    };
    // Like Chrome, a percent width of a table counts as `auto` for its content sizes.
    if table.is_some()
      && !matches!(inputs.available_space.width, Space::Definite(_))
      && !matches!(styled.size.width, Length::Px(_) | Length::Auto)
    {
      preferred.width = None;
    }
    let contain = style.contain;
    let parent = self.slots[index].parent;
    let nested = parent != NONE
      && (self.slots[parent as usize].style.grid.as_deref())
        .is_some_and(|grid| grid.table.is_none());
    let sized = (inputs.known_dimensions.or(preferred))
      .maybe_clamp(min, max)
      .maybe_max(edges);
    // A subgrid fills its area on the axes that take the parent tracks, whatever its sizes say.
    let free = |axis: usize| grid.axes[axis].subgrid && nested;
    let tall = table.and_then(|table| length(table.height, parent_size.height));
    let least = tall.maybe_clamp(min.height, max.height).or(min.height);
    let mut outer = taffy::Size {
      width: [sized.width, inputs.known_dimensions.width][usize::from(free(0))],
      height: [sized.height, inputs.known_dimensions.height][usize::from(free(1))]
        .filter(|_| tall.is_none()),
    };
    // Like Chrome, a table of `auto` width is not wider than its content, also where its parent gives it a width, like
    // beside floats, or an absolute box its insets.
    if let (Some(_), Some(width), Space::Definite(_)) =
      (table, outer.width, inputs.available_space.width)
      && (styled.sizing.as_deref()).is_some_and(|sizing| sizing.width.is_some())
      && (inputs.sizing_mode == SizingMode::InherentSize
        || style.position == taffy::Position::Absolute)
    {
      let inputs = LayoutInput {
        known_dimensions: taffy::Size::NONE,
        available_space: taffy::Size {
          width: Space::MaxContent,
          height: Space::MaxContent,
        },
        run_mode: RunMode::ComputeSize,
        axis: taffy::RequestedAxis::Horizontal,
        ..inputs
      };
      outer.width = Some(width.min(self.compute(node, inputs, None).size.width));
    }
    let horizontal =
      inputs.run_mode == RunMode::ComputeSize && inputs.axis == taffy::RequestedAxis::Horizontal;
    if inputs.run_mode == RunMode::ComputeSize
      && let (Some(width), Some(height)) = (outer.width, outer.height)
      && table.is_none()
      && up.is_none()
    {
      return LayoutOutput::from_outer_size(taffy::Size { width, height });
    }
    if let (true, Some(width), None, None) = (horizontal, outer.width, &up, table) {
      return LayoutOutput::from_outer_size(taffy::Size { width, height: 0. });
    }
    let mut available = [
      outer.width.map(|width| (width - edges.width).max(0.)),
      outer.height.map(|height| (height - edges.height).max(0.)),
    ];
    // The height of a table is its least height without its captions, but its grid area or flex line holds them.
    let own_height = table.is_some() && available[1].is_none() && least.is_some();
    if own_height {
      available[1] = least.map(|height| (height - edges.height).max(0.));
    }
    // The content width that the grid has, when it doesn't take the width of its columns.
    let mut block = available[0];
    if block.is_none() {
      available[0] = match inputs.available_space.width {
        // The min-content width lays out the columns in no room.
        Space::MinContent => Some(0.),
        Space::MaxContent => None,
        // Like Chrome, a grid without a width shrinks to fit.
        Space::Definite(space) => {
          let mut content = |space| {
            let inputs = LayoutInput {
              known_dimensions: taffy::Size::NONE,
              available_space: taffy::Size {
                width: space,
                height: Space::MaxContent,
              },
              run_mode: RunMode::ComputeSize,
              axis: taffy::RequestedAxis::Horizontal,
              ..inputs
            };
            // The content sizes of a box whose size is a function of them are without that function.
            self.natural = true;
            self.compute(node, inputs, None).size.width
          };
          let least = content(Space::MinContent);
          let width = content(Space::MaxContent).min(space).max(least);
          if horizontal {
            return LayoutOutput::from_outer_size(taffy::Size { width, height: 0. });
          }
          block = Some((width - edges.width).max(0.));
          block
        }
      };
    }
    let rtl = styled.flow & Flow::RTL_BLOCK != 0;
    // The gap of the parent for each axis that takes its tracks. The parent tracks hold the subgrid's margin, border
    // and padding at its start and end, and the lines of a subgrid of the other direction go the other way.
    let mut shared = [None; 2];
    let mut mirrored = [false; 2];
    targets.clear();
    let frame = margin + padding + border;
    let frames = [
      if rtl {
        [frame.right, frame.left]
      } else {
        [frame.left, frame.right]
      },
      [frame.top, frame.bottom],
    ];
    for axis in 0..2 {
      inherited[axis].clear();
      names[axis].clear();
      if !grid.axes[axis].subgrid || !nested {
        continue;
      }
      let state = (self.slots[index].cold.as_ref()).and_then(|cold| cold.grid.as_deref());
      let (gap, other) = match up.as_ref() {
        Some(up) => {
          let Some(share) = up.shared[axis] else {
            continue;
          };
          match share.sizes {
            Some(sizes) => inherited[axis].extend_from_slice(sizes),
            None => inherited[axis].resize(share.count, 0.),
          }
          names[axis].extend(share.names());
          (share.gap, share.rtl)
        }
        None => {
          let Some(old) = state.and_then(|state| state.inherited[axis].as_ref()) else {
            continue;
          };
          inherited[axis].extend_from_slice(&old.sizes);
          names[axis].extend_from_slice(&old.names);
          if axis == 1 {
            targets.extend_from_slice(&old.baselines);
          }
          (old.gap, old.rtl)
        }
      };
      if inherited[axis].is_empty() {
        names[axis].clear();
        continue;
      }
      shared[axis] = Some(gap);
      if axis == 0 && other != rtl {
        mirrored[0] = true;
        inherited[0].reverse();
        let count = inherited[0].len();
        for name in &mut names[0] {
          name.1 = count - name.1;
        }
      }
    }
    let gap =
      [0, 1].map(
        |axis| match ([styled.gap.width, styled.gap.height][axis], shared[axis]) {
          (Length::Auto, Some(gap)) => gap,
          (value, _) => length(value, available[axis]).unwrap_or(0.).max(0.),
        },
      );
    // Half of the difference of the gaps goes out of the tracks of a subgrid at its inner lines, and into the
    // contributions of its items there.
    let half = [0, 1].map(|axis| shared[axis].map_or(0., |parent| (gap[axis] - parent) / 2.));
    let sizing = |track, base| sizing(track, base, scale, &styled.scaled);
    let mut explicit = [0; 2];
    let mut fit = [None; 2];
    for axis in 0..2 {
      let own = &grid.axes[axis];
      definitions[axis].clear();
      if shared[axis].is_some() {
        let count = inherited[axis].len();
        let [start, end] = frames[axis];
        definitions[axis].extend(inherited[axis].iter().enumerate().map(|(i, &size)| {
          let size = size
            - if i == 0 { start } else { half[axis] }
            - if i == count - 1 { end } else { half[axis] };
          // Like Chrome, a track can be negative here, so the lines after it stay where the parent has them.
          (Fixed(size), Fixed(size))
        }));
        // Each name list of `subgrid` is a line, and name 0 marks an empty one. An automatic repetition fills the
        // lines that the other lists leave. Lists past the last line don't count.
        let lists = |names: &[(u32, u16)]| {
          (names.iter())
            .map(|line| usize::from(line.1) + 1)
            .max()
            .unwrap_or(0)
        };
        let repeat = own
          .repeat
          .as_deref()
          .filter(|repeat| repeat.tracks.is_empty());
        let (at, len) = repeat.map_or((usize::MAX, 0), |repeat| {
          (usize::from(repeat.at), lists(&repeat.names))
        });
        let fixed = lists(&own.names[usize::from(own.area_names).min(own.names.len())..]);
        let times = (count + 1).saturating_sub(fixed) / len.max(1);
        let repeated = repeat.into_iter().flat_map(|repeat| {
          (0..times).flat_map(move |time| {
            (repeat.names.iter())
              .map(move |&(name, line)| (name, at + time * len + usize::from(line)))
          })
        });
        names[axis].extend(
          (own.names.iter())
            .map(|&(name, line)| {
              let line = usize::from(line);
              (name, if line >= at { line + len * times } else { line })
            })
            .chain(repeated)
            .filter(|&(name, line)| name != 0 && line <= count),
        );
        explicit[axis] = count;
      } else {
        let base = available[axis];
        // Like Chrome, without a size the repetitions fill the max size, or else just reach the min size.
        let limit = |size: taffy::Size<Option<f32>>| {
          [size.width, size.height][axis]
            .map(|size| (size - [edges.width, edges.height][axis]).max(0.))
        };
        let room = (base.map(|base| (base, false)))
          .or(limit(max).map(|max| (max, false)))
          .or(limit(min).map(|min| (min, true)));
        fit[axis] = expand(
          own,
          base,
          room,
          gap[axis],
          scale,
          &styled.scaled,
          &mut definitions[axis],
          &mut names[axis],
        );
        explicit[axis] = (definitions[axis].len())
          .max(usize::from(own.areas))
          .min(4096);
      }
      names[axis].sort_unstable();
      names[axis].dedup();
    }
    let expanded = [definitions[0].len(), definitions[1].len()];
    children.clear();
    children.extend_from_slice(&self.slots[index].children);
    items.clear();
    for &child in children.iter() {
      let child = usize::from(child);
      let slot = &self.slots[child];
      let (own, taffy) = (&slot.style, slot.taffy());
      if taffy.display == taffy::Display::None || taffy.position == taffy::Position::Absolute {
        continue;
      }
      let cell = own.grid_cell();
      let flags = cell.flags;
      let sizing = own.sizing.as_deref();
      let auto = [
        own.size.width == Length::Auto && sizing.is_none_or(|sizing| sizing.width.is_none()),
        own.size.height == Length::Auto
          && !cell.content_height
          && sizing.is_none_or(|sizing| sizing.height.is_none() || sizing.ratio.is_some()),
      ];
      let ratio = own.aspect_ratio.is_some() || sizing.is_some_and(|sizing| sizing.ratio.is_some());
      let alignment = |axis: usize, stretched: bool| {
        let margins = match axis {
          0 => [taffy.margin.left, taffy.margin.right],
          _ => [taffy.margin.top, taffy.margin.bottom],
        }
        .map(|margin| margin.is_auto());
        let value = match axis {
          0 => own.justify_self.or(grid.justify_items),
          _ => own.align_self.or(styled.align_items),
        };
        match (margins, value) {
          ([true, true], _) => (Some(0.5), None),
          ([true, false], _) => (Some(1.), None),
          ([false, true], _) => (Some(0.), None),
          (_, None) if flags & GridItem::REPLACED != 0 => (Some(0.), None),
          // Like Chrome, a box with a ratio takes its size from the other axis when that one is definite: a height
          // of its own or `stretch`, or else a width that stretches.
          (_, None) if ratio && auto[axis] && stretched => (Some(0.), None),
          (_, None | Some(AlignItems::Stretch)) => (None, None),
          (_, Some(AlignItems::Center | AlignItems::SafeCenter)) => (Some(0.5), None),
          (_, Some(AlignItems::FlexEnd | AlignItems::SafeFlexEnd)) => (Some(1.), None),
          (_, Some(AlignItems::FlexStart)) => (Some(0.), None),
          (_, Some(AlignItems::Baseline)) => (Some(0.), (axis == 1).then_some(false)),
          (_, Some(AlignItems::LastBaseline)) => (Some(1.), (axis == 1).then_some(true)),
        }
      };
      let tall = !auto[1] || own.align_self.or(styled.align_items) == Some(AlignItems::Stretch);
      let (column, _) = alignment(0, tall);
      let (row, baseline) = alignment(1, column.is_none() || !auto[0]);
      let subgrid = (own.grid.as_deref()).map_or([false; 2], |own| {
        own.axes.each_ref().map(|axis| axis.subgrid)
      });
      // A subgrid fills its area on the axes that take the parent tracks.
      let run = table.is_some() && stand_in(self.slots, child).is_some();
      items.push(Item {
        node: child,
        align: [column.filter(|_| !subgrid[0]), row.filter(|_| !subgrid[1])],
        baseline: baseline.filter(|_| !subgrid[1]),
        flags,
        subgrid,
        auto,
        ratio,
        run,
      });
    }
    // The notes of a table hold one entry for each item, so they shrink with the items.
    if table.is_some()
      && let Some(state) = self.slots[index]
        .cold
        .as_mut()
        .and_then(|cold| cold.grid.as_mut())
    {
      state.notes.truncate(items.len());
    }
    let across = usize::from(grid.column_flow);
    let down = 1 - across;
    let cached = (!self.exact)
      .then(|| self.slots[index].cold.as_ref()?.grid.as_deref())
      .flatten()
      .filter(|state| {
        state
          .placed
          .as_ref()
          .is_some_and(|style| Rc::ptr_eq(style, &grid))
          && state.explicit == explicit
          && state.expanded == expanded
          && (0..2).all(|axis| {
            state.names[axis][..]
              == names[axis][..usize::from(shared[axis].is_some()) * names[axis].len()]
          })
          && state.key.len() == items.len()
          && (state.key.iter().zip(items.iter())).all(|(&(node, cell), item)| {
            node as usize == item.node && cell == *self.slots[item.node].style.grid_cell()
          })
      });
    let mut count = match cached {
      Some(state) => {
        cells.clear();
        cells.extend_from_slice(&state.cells);
        row_lanes.clone_from(&state.rows);
        state.count
      }
      None if let Some(table) = table => {
        // Like Chrome, each row, also one without cells, caption and run of cells outside rows is a row of the grid,
        // a cell takes the first free columns of its row, and its rows end with its row group.
        at_of.clear();
        row_lanes.clear();
        // The group of each row of the grid, then the end of its group.
        lanes.clear();
        let mut row = None;
        for item in items.iter() {
          let [key, group] = self.slots[item.node].style.grid_cell().table;
          if row != Some(key) {
            let rest = &table.rows[row_lanes.len()..];
            let skip = match item.flags & GridItem::BOTTOM {
              0 => rest.iter().position(|&(row, _)| row[0] == key),
              _ => Some(rest.len()),
            };
            for &(row, _) in &rest[..skip.unwrap_or(0)] {
              row_lanes.push(lanes.len());
              lanes.push(row[1] as usize);
            }
            if skip.is_some_and(|skip| skip < rest.len()) {
              row_lanes.push(lanes.len());
            }
            let caption = item.flags & GridItem::CAPTION != 0;
            lanes.push(if caption { usize::MAX } else { group as usize });
            row = Some(key);
          }
          at_of.push([0, lanes.len() - 1]);
        }
        for &(row, _) in &table.rows[row_lanes.len()..] {
          row_lanes.push(lanes.len());
          lanes.push(row[1] as usize);
        }
        let mut end = lanes.len();
        for lane in (0..lanes.len()).rev() {
          let group = lanes[lane];
          lanes[lane] = end;
          if lane > 0 && lanes[lane - 1] != group {
            end = lane;
          }
        }
        let mut slots = Slots::default();
        let mut wide = false;
        placed.clear();
        for (i, item) in items.iter().enumerate() {
          let lines = self.slots[item.node].style.grid_cell().lines;
          let span = |axis: usize| match lines[axis][1] {
            GridLine::Span(span) => usize::from(span).max(1),
            _ => 1,
          };
          let lane = at_of[i][1];
          let [columns, rows] = [span(0), span(1).min(lanes[lane] - lane)];
          wide |= columns > 1 && !item.run;
          at_of[i][0] = match item.flags & GridItem::CAPTION {
            0 => slots.place(lane, columns, rows),
            _ => 0,
          };
          placed.push(([None; 2], [columns, rows]));
        }
        // Like Chrome, columns past the last `<col>` with a width where no cell starts are no columns of their own.
        if !table.fixed && wide {
          let kept = (table.columns.iter())
            .rposition(|width| *width != Length::Auto)
            .map_or(0, |at| at + 1);
          let real = slots.merge(kept);
          for (at, (_, span)) in at_of.iter_mut().zip(placed.iter_mut()) {
            let end = real(at[0] + span[0]);
            at[0] = real(at[0]);
            span[0] = end.saturating_sub(at[0]).max(1);
          }
        }
        let columns = at_of
          .iter()
          .zip(placed.iter())
          .map(|(at, (_, span))| at[0] + span[0])
          .max()
          .unwrap_or(0)
          .min(4096);
        let count = [columns, lanes.len()];
        cells.clear();
        cells.extend((at_of.iter().zip(placed.iter()).zip(items.iter())).map(
          |((at, (_, span)), item)| match item.flags & GridItem::CAPTION {
            0 => [at[0], at[1], span[0], span[1]],
            _ => [0, at[1], count[0], 1],
          },
        ));
        if !self.exact {
          let state = self.slots[index].cold_mut().grid.get_or_insert_default();
          let mut key = mem::take(&mut state.key);
          key.clear();
          key.extend(
            (items.iter()).map(|item| (item.node as u32, *self.slots[item.node].style.grid_cell())),
          );
          let state = self.slots[index].cold_mut().grid.get_or_insert_default();
          (state.placed, state.explicit, state.expanded, state.key) =
            (Some(grid.clone()), explicit, expanded, key);
          state.cells.clone_from(cells);
          state.rows.clone_from(row_lanes);
          state.heights.iter_mut().for_each(Vec::clear);
          state.count = count;
          state.names.iter_mut().for_each(Vec::clear);
        }
        count
      }
      None => {
        row_lanes.clear();
        placed.clear();
        placed.extend((items.iter()).map(|item| {
          let cell = self.slots[item.node].style.grid_cell();
          let (mut position, mut span) = ([None; 2], [1; 2]);
          for axis in 0..2 {
            (position[axis], span[axis]) =
              placement(cell.lines[axis], &names[axis], explicit[axis]);
            // Like Chrome, lines outside a subgrid axis move into it before the items without lines take their
            // places, when the items flow along that axis. Otherwise they move after placement.
            if shared[axis].is_some() && axis == across {
              let start = position[axis].map(|line| line.min(explicit[axis] - 1));
              position[axis] = start;
              span[axis] = span[axis].min(explicit[axis] - start.unwrap_or(0));
            }
          }
          (position, span)
        }));
        let dense = grid.dense;
        let mut count = explicit;
        for (position, span) in placed.iter() {
          count[across] = count[across].max(position[across].unwrap_or(0) + span[across]);
        }
        // Like Chrome, a grid without items and tracks has no columns.
        if !placed.is_empty() {
          count[across] = count[across].max(1);
        }
        // The rows of `occupied` that this placement uses.
        let mut rows = 0;
        let fits = |occupied: &[Vec<bool>], at: [usize; 2], span: [usize; 2]| {
          (at[down]..at[down] + span[down]).all(|y| {
            occupied.get(y).is_none_or(|row| {
              row
                .get(at[across]..(at[across] + span[across]).min(row.len()))
                .is_none_or(|cells| !cells.contains(&true))
            })
          })
        };
        let mark =
          |occupied: &mut Vec<Vec<bool>>, rows: &mut usize, at: [usize; 2], span: [usize; 2]| {
            let end = [at[0] + span[0], at[1] + span[1]];
            if *rows < end[down] {
              if occupied.len() < end[down] {
                occupied.resize_with(end[down], Vec::new);
              }
              occupied[*rows..end[down]].iter_mut().for_each(Vec::clear);
              *rows = end[down];
            }
            for row in &mut occupied[at[down]..end[down]] {
              if row.len() < end[across] {
                row.resize(end[across], false);
              }
              row[at[across]..end[across]].fill(true);
            }
          };
        at_of.clear();
        at_of.resize(placed.len(), [0; 2]);
        for (index, (position, span)) in placed.iter().enumerate() {
          if let [Some(column), Some(row)] = *position {
            at_of[index] = [column, row];
            if table.is_none() {
              mark(occupied, &mut rows, at_of[index], *span);
            }
          }
        }
        // Bound dense-placement cell scans, then fall back to sparse placement.
        let mut budget = 1usize << 24;
        // The next free place in each lane of the items with only a lane.
        lanes.clear();
        for (index, (position, span)) in placed.iter().enumerate() {
          if let (None, Some(lane)) = (position[across], position[down]) {
            let mut at = [0; 2];
            at[down] = lane;
            at[across] = match dense && budget > 0 {
              true => 0,
              false => lanes.get(lane).copied().unwrap_or(0),
            };
            while budget > 0
              && !fits(&occupied[..rows], at, *span)
              && at[across] + span[across] < 4096
            {
              budget = budget.saturating_sub(span[0] * span[1]);
              at[across] += 1;
            }
            if lanes.len() <= lane {
              lanes.resize(lane + 1, 0);
            }
            lanes[lane] = at[across] + span[across];
            count[across] = count[across].max(at[across] + span[across]);
            at_of[index] = at;
            mark(occupied, &mut rows, at, *span);
          }
        }
        let mut cursor = [0; 2];
        let mut free = 0;
        for (index, (position, span)) in placed.iter().enumerate() {
          if position[down].is_some() {
            continue;
          }
          let dense = dense && budget > 0;
          let mut at = cursor;
          if dense {
            while occupied[..rows].get(free).is_some_and(|row: &Vec<bool>| {
              row.len() >= count[across] && !row[..count[across]].contains(&false)
            }) {
              free += 1;
            }
            budget = budget.saturating_sub(count[across]);
            at = [0; 2];
            at[down] = free;
          }
          if let Some(fixed) = position[across] {
            if !dense && fixed < at[across] {
              at[down] += 1;
            }
            at[across] = fixed;
            while budget > 0 && !fits(&occupied[..rows], at, *span) && at[down] < 4096 {
              budget = budget.saturating_sub(span[0] * span[1]);
              at[down] += 1;
            }
          } else {
            loop {
              if at[across] + span[across] > count[across] {
                at[across] = 0;
                at[down] += 1;
              }
              if at[down] >= 4096 || budget == 0 || fits(&occupied[..rows], at, *span) {
                break;
              }
              budget = budget.saturating_sub(span[0] * span[1]);
              at[across] += 1;
            }
          }
          at[down] = at[down].min(4096 - span[down]);
          at_of[index] = at;
          mark(occupied, &mut rows, at, *span);
          cursor = at;
          cursor[across] += span[across];
        }
        for (at, (_, span)) in at_of.iter().zip(placed.iter()) {
          for axis in 0..2 {
            count[axis] = count[axis].max(at[axis] + span[axis]);
          }
        }
        cells.clear();
        cells.extend((at_of.iter().zip(placed.iter()).zip(items.iter())).map(
          |((at, (_, span)), item)| {
            let mut cell = [at[0], at[1], span[0], span[1]];
            if item.flags & GridItem::CAPTION != 0 {
              cell[2] = count[0];
            }
            for axis in 0..2 {
              if shared[axis].is_some() {
                cell[axis] = cell[axis].min(explicit[axis] - 1);
                cell[axis + 2] = cell[axis + 2].min(explicit[axis] - cell[axis]);
              }
            }
            cell
          },
        ));
        if !self.exact {
          let state = self.slots[index].cold_mut().grid.get_or_insert_default();
          let mut key = mem::take(&mut state.key);
          key.clear();
          key.extend(
            (items.iter()).map(|item| (item.node as u32, *self.slots[item.node].style.grid_cell())),
          );
          let state = self.slots[index].cold_mut().grid.get_or_insert_default();
          (state.placed, state.explicit, state.expanded, state.key) =
            (Some(grid.clone()), explicit, expanded, key);
          state.cells.clone_from(cells);
          state.rows.clone_from(row_lanes);
          state.count = count;
          for axis in 0..2 {
            state.names[axis].clear();
            if shared[axis].is_some() {
              state.names[axis].extend_from_slice(&names[axis]);
            }
          }
        }
        count
      }
    };
    for axis in 0..2 {
      let count = match shared[axis] {
        Some(_) => explicit[axis],
        None if table.is_some() && axis == 1 => count[axis],
        None => count[axis].min(4096),
      };
      let (auto, base) = (&grid.axes[axis].auto, available[axis]);
      let defined = definitions[axis].len();
      definitions[axis].extend((defined..count).map(|i| {
        (auto.get((i - defined) % auto.len().max(1)))
          .map_or((Auto, Auto), |&track| sizing(track, base))
      }));
    }
    // `auto-fit` drops the repeated tracks without items. `remap` gives each line of the grid its line after that.
    let placed_count = [definitions[0].len(), definitions[1].len()];
    for axis in 0..2 {
      remap[axis].clear();
      let Some((start, length)) = fit[axis] else {
        continue;
      };
      used.clear();
      used.extend((0..definitions[axis].len()).map(|i| !(start..start + length).contains(&i)));
      for cell in cells.iter() {
        if let Some(range) = used.get_mut(cell[axis]..cell[axis] + cell[axis + 2]) {
          range.fill(true);
        }
      }
      let mut next = 0;
      remap[axis].extend(used.iter().chain([&true]).map(|&used| {
        next += usize::from(used);
        next - usize::from(used)
      }));
      for cell in cells.iter_mut() {
        cell[axis] = remap[axis].get(cell[axis]).copied().unwrap_or(0);
      }
      let mut kept = used.iter();
      definitions[axis].retain(|_| *kept.next().unwrap());
      count[axis] = definitions[axis].len();
    }
    // Widths of `<col>`, `<colgroup>` and cells size the columns, only of the first row with `table-layout: fixed`.
    columns.clear();
    percents.clear();
    if let Some(table) = table {
      let count = definitions[0].len();
      let base = available[0].map_or(0., |width| width - count.saturating_sub(1) as f32 * gap[0]);
      let basis = available[0].map(|_| base);
      columns
        .extend((0..count).map(|i| table.columns.get(i).and_then(|&width| length(width, basis))));
      let fixed = table.fixed && available[0].is_some();
      percents.resize(count, 0.);
      for (i, (item, cell)) in items.iter().zip(cells.iter()).enumerate() {
        if cell[2] != 1 || fixed && cell[1] != 0 || item.flags & GridItem::CAPTION != 0 {
          continue;
        }
        let percent = match self.slots[item.node].style.grid_cell().width {
          crate::CellWidth::Auto => continue,
          crate::CellWidth::Share(share) => Some(f32::from_bits(share).max(0.)),
          crate::CellWidth::Px(_) => None,
        };
        let size = match percent {
          Some(percent) => {
            if let Some(old) = percents.get_mut(cell[0]) {
              *old = old.max(percent);
            }
            match available[0] {
              Some(_) => percent * base,
              None => continue,
            }
          }
          // Like Chrome, a width of a cell is the least width of its column, which its content can widen.
          None => match self.slots[item.node].style.grid_cell().width {
            crate::CellWidth::Px(width) if fixed => to_layout_unit(f32::from_bits(width), scale),
            crate::CellWidth::Px(width) => {
              let note = (!self.exact).then(|| noted(self.slots, index, i, item.node)[0]);
              let least = note.filter(|least| !least.is_nan()).unwrap_or_else(|| {
                let guesses = self.guesses;
                let least = self.outer_width(item.node, Space::MinContent, None);
                if note.is_some() && self.guesses == guesses {
                  noted(self.slots, index, i, item.node)[0] = least;
                }
                least
              });
              to_layout_unit(f32::from_bits(width), scale).max(least)
            }
            _ => continue,
          },
        };
        if let Some(slot) = columns.get_mut(cell[0]) {
          *slot = match *slot {
            Some(old) if fixed => Some(old),
            Some(old) => Some(old.max(size)),
            None => Some(size),
          };
        }
      }
      for (item, cell) in items.iter().zip(cells.iter()).filter(|(item, _)| item.run) {
        let run = stand_in(self.slots, item.node).unwrap();
        for (slot, &[.., wanted]) in columns.iter_mut().skip(cell[0]).zip(run.columns.iter()) {
          if !wanted.is_nan() {
            *slot = Some(slot.map_or(wanted, |old| old.max(wanted)));
          }
        }
      }
      // Like Chrome, the percentages of an auto layout count from the first column until they reach 100%.
      let mut rest = 1f32;
      for (percent, size) in percents
        .iter_mut()
        .zip(columns.iter_mut())
        .filter(|_| !fixed)
      {
        if *percent > rest {
          *percent = rest;
          *size = size.and(available[0].map(|_| rest * base));
        }
        rest -= *percent;
      }
      if fixed {
        // Percentages over the width that other sizes leave shrink to it.
        let share = |percent: bool| -> f32 {
          let sizes = columns.iter().zip(percents.iter());
          let sizes = sizes.filter(|(_, share)| (**share > 0.) == percent);
          sizes.filter_map(|(size, _)| *size).sum()
        };
        let (taken, rest) = (share(true), (base - share(false)).max(0.));
        if taken > rest {
          for (size, _) in
            (columns.iter_mut().zip(percents.iter())).filter(|(_, share)| **share > 0.)
          {
            *size = size.map(|size| size * rest / taken);
          }
        }
        for (track, size) in definitions[0].iter_mut().zip(columns.iter()) {
          *track = match *size {
            Some(size) => (Fixed(size), Fixed(size)),
            None => (Fixed(0.), Flex(1.)),
          };
        }
      } else if columns.iter().any(Option::is_none) || percents.iter().any(|&percent| percent > 0.)
      {
        for (track, size) in definitions[0].iter_mut().zip(columns.iter()) {
          if let Some(size) = *size {
            *track = (Auto, Fixed(size));
          }
        }
      }
    }
    // A caption sits outside the border and padding of its table: top, right, bottom, left. An anonymous table
    // has only its gaps inside the box around it.
    let anonymous = table.is_some_and(|table| table.anonymous);
    let outside = match table {
      Some(_) if anonymous => [gap[1], gap[0], gap[1], gap[0]],
      Some(_) => {
        let edges = padding + border;
        [edges.top, edges.right, edges.bottom, edges.left]
      }
      None => [0.; 4],
    };
    let starts = |sizes: &[f32], starts: &mut Vec<f32>| {
      let mut sum = 0f32;
      starts.clear();
      starts.push(0.);
      starts.extend(sizes.iter().map(|size| {
        sum += size;
        sum
      }));
    };
    // The start and the size of an area of tracks.
    let area = |starts: &[f32], offset: f32, gap: f32, start: usize, span: usize| {
      let last = starts.len() - 1;
      let [from, to] = [start.min(last), (start + span).min(last)];
      [
        offset + starts[from] + start as f32 * gap,
        starts[to] - starts[from] + span.saturating_sub(1) as f32 * gap,
      ]
    };
    let mut used_gap = gap;
    let mut offsets = [0.; 2];
    let mut height = None;
    // For each item: its margin box place in the columns, the width of its area, and its margin box size.
    boxes.clear();
    boxes.resize(cells.len(), [0f32; 4]);
    shims.clear();
    let guesses = self.guesses;
    for axis in 0..2 {
      if axis == 1 {
        starts(&sizes[0], &mut lines[0]);
        aligned.clear();
        for (i, (item, cell)) in items.iter().zip(cells.iter()).enumerate() {
          let child = item.node;
          if item.run {
            let run = stand_in(self.slots, child).unwrap();
            let moved = (run.columns.iter().enumerate()).any(|(c, column)| {
              !column[2].is_nan()
                && area(&lines[0], offsets[0], used_gap[0], cell[0] + c, 1)[1] != column[2]
            });
            let rows = run.heights.iter().sum::<f32>() + gap[1] * cell[3].saturating_sub(1) as f32;
            if moved && !self.exact {
              let missed = &self.slots[child].state.as_ref().unwrap();
              let missed = &missed.downcast_ref::<crate::StandIn>().unwrap().missed;
              missed.set(missed.get() | 8);
            }
            self.guesses += u32::from(moved);
            let [x, area] = area(&lines[0], offsets[0], used_gap[0], cell[0], cell[2]);
            boxes[i] = [x, area, area, rows];
            continue;
          }
          let [x, area] = area(&lines[0], offsets[0], used_gap[0], cell[0], cell[2]);
          let caption = item.flags & GridItem::CAPTION != 0;
          let [x, area] = match caption {
            true => [x - outside[3], area + outside[1] + outside[3]],
            false => [x, area],
          };
          let fraction = item.align[0];
          let taffy = self.slots[child].taffy();
          let ratio = (taffy.aspect_ratio).or_else(|| {
            (self.slots[child].style.sizing.as_deref()).and_then(|sizing| sizing.ratio)
          });
          let margin = taffy.margin.resolve_or_zero(Some(area), calc);
          let limits = taffy::Size {
            width: Some(area),
            height: None,
          };
          let adjust = super::adjust(taffy, Some(area));
          let [least, most] = [taffy.min_size, taffy.max_size]
            .map(|size| (size.width.maybe_resolve(Some(area), calc)).maybe_add(adjust.width));
          let sides = (taffy.padding.resolve_or_zero(Some(area), calc)
            + taffy.border.resolve_or_zero(Some(area), calc))
          .horizontal_axis_sum();
          let margins = margin.left + margin.right;
          // A box with a ratio takes its width from a definite height, as in a block.
          // A replaced item fills its area only when it stretches by its own alignment.
          let fills = item.auto[0]
            && (item.flags & GridItem::REPLACED == 0 || fraction.is_none())
            && !(item.ratio && !item.auto[1]);
          // The min and max height of a box with a ratio limit its width too, and its min and max width win.
          let [least, most] = match ratio.filter(|_| fills) {
            Some(ratio) => {
              let [low, high] = [taffy.min_size.height, taffy.max_size.height].map(|size| {
                (size.maybe_resolve(None, calc)).map(|size| size * ratio + adjust.width)
              });
              let [low, high] = [low.maybe_min(most), high.maybe_max(least)];
              [least.or(low), most.or(high)]
            }
            None => [least, most],
          };
          // A box with a ratio in rows of a length takes its width from its height there: the rows when it stretches,
          // or its own height, which can be a percentage of them.
          let ratio_width = ratio
            .filter(|_| {
              item.auto[0] && fraction.is_some() && (!item.auto[1] || item.align[1].is_none())
            })
            .and_then(|ratio| {
              let rows = definitions[1].get(cell[1]..cell[1] + cell[3])?;
              let rows = rows
                .iter()
                .map(|track| match *track {
                  (Fixed(low), Fixed(high)) if low == high => Some(low),
                  _ => None,
                })
                .sum::<Option<f32>>()?
                + gap[1] * cell[3].saturating_sub(1) as f32;
              let vertical = taffy
                .margin
                .resolve_or_zero(Some(area), calc)
                .vertical_axis_sum();
              let height = match item.auto[1] {
                true => rows - vertical - adjust.height,
                false => taffy.size.height.maybe_resolve(Some(rows), calc)?,
              };
              Some(height.max(0.) * ratio + adjust.width + margins)
            });
          let size = if table.is_some() || item.subgrid[0] {
            area
          } else if let Some(width) = ratio_width {
            width
          } else if fraction.is_none() && item.flags & GridItem::FILL != 0 {
            area.max(self.outer_width(child, Space::MinContent, Some(area)))
          } else if fraction.is_some() && item.auto[0] {
            let max = self.outer_width(child, Space::MaxContent, Some(area));
            max
              .min(area)
              .max(self.outer_width(child, Space::MinContent, Some(area)))
          } else if fills {
            (area - margins).maybe_clamp(least, most).max(sides) + margins
          } else {
            let space = taffy::Size {
              width: Space::Definite((area - margins).max(0.)),
              height: Space::MaxContent,
            };
            let width = self
              .compute_child_layout(
                NodeId::from(child),
                input(
                  taffy::Size::NONE,
                  limits,
                  space,
                  RunMode::ComputeSize,
                  RequestedAxis::Horizontal,
                ),
              )
              .size
              .width;
            width + margins
          };
          let width = match item.subgrid[0] {
            true => (size - margins).max(0.),
            false => (size - margins).maybe_clamp(least, most).max(0.),
          };
          // A subgrid of columns is as tall as its rows on the parent's columns. The items of a subgrid of rows
          // give the rows their heights.
          if item.subgrid[0] {
            let share = Share {
              count: cell[2],
              sizes: Some(&sizes[0][cell[0]..cell[0] + cell[2]]),
              gap: used_gap[0],
              names: &names[0],
              areas: &grid.axes[0].names[..usize::from(grid.axes[0].area_names)],
              first: cell[0],
              rtl,
              baselines: &[],
            };
            self.inherit(child, 0, share);
          }
          let height = match item.baseline {
            _ if item.subgrid[1] => 0.,
            Some(false) if table.is_some() => {
              let note = (!self.exact).then(|| *noted(self.slots, index, i, child));
              let [height, offset] = match note {
                Some([.., at, block, height, offset]) if at == width && block == area => {
                  [height, offset]
                }
                _ => {
                  // Warning: the baseline of a cell is measured without its lift, or it would keep the lift out.
                  self.lift(child, 0.);
                  let guesses = self.guesses;
                  let output = self.compute_child_layout(
                    NodeId::from(child),
                    input(
                      taffy::Size {
                        width: Some(width),
                        height: None,
                      },
                      limits,
                      taffy::Size {
                        width: Space::Definite(width),
                        height: Space::MaxContent,
                      },
                      RunMode::PerformLayout,
                      RequestedAxis::Both,
                    ),
                  );
                  // Like Chrome, a cell without a line gives the bottom of its content, not of its box.
                  let base =
                    (output.baselines.first).unwrap_or_else(|| self.content_bottom(child, area));
                  let found = [
                    output.size.height + margin.top + margin.bottom,
                    margin.top + base,
                  ];
                  if !self.exact && self.guesses == guesses {
                    noted(self.slots, index, i, child)[2..]
                      .copy_from_slice(&[width, area, found[0], found[1]]);
                  }
                  found
                }
              };
              aligned.push((i, cell[1] * 2, offset));
              height
            }
            Some(last) => {
              let output = self.compute_child_layout(
                NodeId::from(child),
                input(
                  taffy::Size {
                    width: Some(width),
                    height: None,
                  },
                  limits,
                  taffy::Size {
                    width: Space::Definite(width),
                    height: Space::MaxContent,
                  },
                  RunMode::PerformLayout,
                  RequestedAxis::Both,
                ),
              );
              let height = output.size.height + margin.top + margin.bottom;
              let base = match last {
                true => output.baselines.last,
                false => output.baselines.first,
              };
              let border = output.size.height;
              let offset = match last {
                true => margin.bottom + border - base.unwrap_or(border),
                false => margin.top + base.unwrap_or(border),
              };
              let row = if last { cell[1] + cell[3] - 1 } else { cell[1] };
              aligned.push((i, row * 2 + usize::from(last), offset));
              height
            }
            None if table.is_some() && !self.exact => match *noted(self.slots, index, i, child) {
              [.., at, block, height, _] if at == width && block == area => height,
              _ => {
                let guesses = self.guesses;
                let height = self.outer_height(child, Some(width), area);
                if self.guesses == guesses {
                  noted(self.slots, index, i, child)[2..5].copy_from_slice(&[width, area, height]);
                }
                height
              }
            },
            None => self.outer_height(child, Some(width), area),
          };
          boxes[i] = [
            x + (area - size) * fraction.unwrap_or(0.),
            area,
            size,
            height,
          ];
        }
        // The free height of a table goes to its rows.
        if table.is_some() {
          for (item, (cell, place)) in items.iter().zip(cells.iter().zip(boxes.iter())) {
            if item.flags & GridItem::CAPTION != 0 {
              let height = (place[3] - gap[1]).max(0.);
              definitions[1][cell[1]] = (Fixed(height), Fixed(height));
            }
          }
        }
      }
      let sized = |cell: &[usize; 4]| {
        available[axis].is_some()
          && (definitions[axis].get(cell[axis]..cell[axis] + cell[axis + 2])).is_some_and(
            |tracks| {
              tracks.iter().all(|&(min, max)| {
                !matches!(min, MinContent | MaxContent | Auto)
                  && !matches!(max, MinContent | MaxContent | Auto | FitContent(_))
              })
            },
          )
      };
      contributions.clear();
      lent.clear();
      tallest.clear();
      let basis = available[0].unwrap_or(0.);
      let giving = up.as_ref().is_some_and(|up| up.axis == axis);
      for (i, (item, cell)) in items.iter().zip(cells.iter()).enumerate() {
        if shared[axis].is_some() && !giving {
          break;
        }
        // The items of a subgrid of rows can align on the baselines of the parent, also in rows of a length.
        if sized(cell) && !giving && !(axis == 1 && item.subgrid[1]) {
          continue;
        }
        if item.run {
          let run = stand_in(self.slots, item.node).unwrap();
          match axis {
            0 => contributions.extend(
              (run.columns.iter().enumerate())
                .filter(|(_, column)| !column[0].is_nan())
                .map(|(c, &[min, max, ..])| (cell[0] + c, 1, [min, min, max])),
            ),
            _ => contributions.extend(
              (run.heights.iter().enumerate())
                .map(|(row, &height)| (cell[1] + row, 1, [height; 3])),
            ),
          }
          continue;
        }
        let caption = item.flags & GridItem::CAPTION != 0;
        if !item.subgrid[axis] {
          let [min, max] = match axis {
            // A caption widens the table to its min-content width only.
            0 if caption => {
              [self.outer_width(item.node, Space::MinContent, None) - outside[1] - outside[3]; 2]
            }
            0 => {
              let noting = table.is_some() && !self.exact;
              let note = noting.then(|| *noted(self.slots, index, i, item.node));
              let [min, max] = match note {
                Some([min, max, ..]) if !min.is_nan() && !max.is_nan() => [min, max],
                _ => {
                  let guesses = self.guesses;
                  let sizes = [Space::MinContent, Space::MaxContent]
                    .map(|space| self.outer_width(item.node, space, None));
                  if noting && self.guesses == guesses {
                    noted(self.slots, index, i, item.node)[..2].copy_from_slice(&sizes);
                  }
                  sizes
                }
              };
              // Like Chrome, a cell with a width wants that width, or else its min-content width.
              match self.slots[item.node].style.grid_cell().width {
                crate::CellWidth::Px(width) => {
                  [min, min.max(to_layout_unit(f32::from_bits(width), scale))]
                }
                _ => [min, max],
              }
            }
            // A caption takes the border spacing beside it from its row.
            _ => [boxes[i][3] - if caption { gap[1] } else { 0. }; 2],
          };
          let least = self
            .least(item.node, axis, basis)
            .map_or(min, |least| least.min(min));
          if axis == 1
            && let Ok(at) = aligned.binary_search_by_key(&i, |entry| entry.0)
          {
            lent.push((contributions.len(), aligned[at].1, aligned[at].2));
            // Like Chrome, a cell on a baseline takes its content below the baseline, and else its own height.
            if table.is_some() {
              let taffy = self.slots[item.node].taffy();
              let area = boxes[i][1];
              let [margin, padding, border] = [
                taffy.margin.resolve_or_zero(Some(area), calc),
                taffy.padding.resolve_or_zero(Some(area), calc),
                taffy.border.resolve_or_zero(Some(area), calc),
              ];
              let below = margin.top + padding.bottom + border.bottom + margin.bottom;
              let extent = self.content_bottom(item.node, area) + below;
              contributions.push((cell[1], cell[3], [extent; 3]));
            }
          }
          contributions.push((cell[axis], cell[axis + 2], [least, min, max]));
          continue;
        }
        // A subgrid gives the contributions of its items, in a pass of its own that the cache doesn't keep.
        let share = |at: usize| {
          item.subgrid[at].then(|| Share {
            count: cell[at + 2],
            sizes: (at < axis).then(|| &sizes[at][cell[at]..cell[at] + cell[at + 2]]),
            gap: used_gap[at],
            names: &names[at],
            areas: &grid.axes[at].names[..usize::from(grid.axes[at].area_names)],
            first: cell[at],
            rtl,
            baselines: &[],
          })
        };
        let margin =
          (self.slots[item.node].taffy().margin).resolve_or_zero(Some(boxes[i][1]), calc);
        let width = (boxes[i][2] - margin.left - margin.right).max(0.);
        let (from, aligning) = (contributions.len(), lent.len());
        let mut inner = self.grids.pop().unwrap_or_default();
        self.lay_out_grid(
          NodeId::from(item.node),
          input(
            taffy::Size {
              width: (axis == 1).then_some(width),
              height: None,
            },
            taffy::Size {
              width: (axis == 1).then_some(boxes[i][1]),
              height: None,
            },
            taffy::Size {
              width: match axis {
                0 => Space::MaxContent,
                _ => Space::Definite(width),
              },
              height: Space::MaxContent,
            },
            RunMode::ComputeSize,
            [RequestedAxis::Horizontal, RequestedAxis::Vertical][axis],
          ),
          &mut inner,
          Some(Up {
            axis,
            shared: [share(0), share(1)],
            out: contributions,
            baselines: lent,
          }),
        );
        self.grids.push(inner);
        for contribution in &mut contributions[from..] {
          contribution.0 += cell[axis];
        }
        for entry in &mut lent[aligning..] {
          entry.1 += cell[1] * 2;
        }
      }
      if axis == 0 {
        // Percent columns grow to their share of the table, beyond the content of their cells only when there
        // is room.
        contributions.extend(
          (columns.iter().enumerate())
            .filter(|&(i, _)| percents.get(i).is_none_or(|&percent| percent == 0.))
            .filter_map(|(i, size)| size.map(|size| (i, 1, [0., 0., size]))),
        );
      } else if let Some(table) = table {
        // The height of a row is the least height of its cells.
        contributions.extend(
          (table.rows.iter().zip(row_lanes.iter()))
            .filter(|((_, height), _)| height.0 > 0.)
            .map(|((_, height), &lane)| (lane, 1, [to_layout_unit(height.0, scale); 3])),
        );
      }
      // A baseline of an item in a subgrid of rows is a distance from the edge of its row in the parent, where the
      // first and last rows start and end at the margin of the subgrid.
      let edge = |key: usize| match key % 2 {
        0 if key == 0 => frames[1][0],
        1 if key / 2 + 1 == explicit[1] => frames[1][1],
        _ => half[1],
      };
      if axis == 1 && !giving && !(aligned.is_empty() && lent.is_empty() && targets.is_empty()) {
        tallest.resize(2 * count[1].max(1), f32::NEG_INFINITY);
        for &(_, key, offset) in aligned.iter().chain(lent.iter()) {
          tallest[key] = tallest[key].max(offset);
        }
        for (key, &target) in targets.iter().enumerate().take(tallest.len()) {
          tallest[key] = tallest[key].max(target - edge(key));
        }
        shims.resize(cells.len(), 0.);
        for &(i, key, offset) in aligned.iter() {
          shims[i] = tallest[key] - offset;
        }
        for &(at, key, offset) in lent.iter() {
          let shim = tallest[key] - offset;
          contributions[at].2 = contributions[at].2.map(|value| value + shim);
        }
      }
      if giving && let Some(up) = up.as_mut() {
        let count = explicit[axis];
        let [start, end] = frames[axis];
        let base = up.out.len();
        (up.baselines)
          .extend((lent.iter()).map(|&(at, key, offset)| (base + at, key, offset + edge(key))));
        up.out
          .extend(contributions.iter().map(|&(first, span, values)| {
            let add = if first == 0 { start } else { half[axis] }
              + if first + span >= count {
                end
              } else {
                half[axis]
              };
            let first = if mirrored[axis] {
              count - first - span
            } else {
              first
            };
            (first, span, values.map(|value| value + add))
          }));
        return LayoutOutput::HIDDEN;
      }
      let content = [styled.justify_content, styled.align_content][axis];
      let stretch = matches!(content, None | Some(AlignContent::Stretch));
      let mut space = available[axis];
      if axis == 1 && own_height {
        space = space.map(|space| {
          space
            + (items.iter().zip(boxes.iter()))
              .filter(|(item, _)| item.flags & GridItem::CAPTION != 0)
              .map(|(_, place)| place[3])
              .sum::<f32>()
        });
      }
      let tables = axis == 0 && table.is_some();
      sizes[axis].clear();
      sizes[axis].extend_from_slice(size(
        &definitions[axis],
        contributions,
        gap[axis],
        space,
        stretch && !(axis == 1 && table.is_some()),
        tables,
        axis == 1,
        scratch_tracks,
      ));
      if axis == 1
        && table.is_some()
        && !self.exact
        && inputs.run_mode == RunMode::PerformLayout
        && let Some(state) = (self.slots[index].cold.as_mut()).and_then(|cold| cold.grid.as_mut())
      {
        let [widths, heights] = &mut state.heights;
        widths.clear();
        heights.clear();
        if self.guesses == guesses {
          let columns =
            (0..sizes[0].len()).map(|c| area(&lines[0], offsets[0], used_gap[0], c, 1)[1]);
          widths.extend(columns);
          heights.extend_from_slice(&sizes[1]);
        }
      }
      // Like Chrome, a table is never narrower than its columns.
      if let (0, Some(table), Some(room)) = (axis, table, available[0])
        && !table.boxed
      {
        let extent =
          sizes[0].iter().sum::<f32>() + sizes[0].len().saturating_sub(1) as f32 * gap[0];
        if extent > room + 1e-3 {
          (available[0], block) = (Some(extent), Some(extent));
          outer.width = outer.width.map(|_| extent + edges.width);
        }
      }
      // Like Chrome, the free height of a table goes to its rows without a height of their own or of a cell, by
      // their heights, or else to all its rows. Captions keep theirs.
      if let (1, Some(table), Some(space), true) = (axis, table, space, stretch) {
        let rows = &mut sizes[1];
        let free = space - rows.iter().sum::<f32>() - rows.len().saturating_sub(1) as f32 * gap[1];
        if free > 0. && !rows.is_empty() {
          // Warning: a row run records intrinsic heights. Its cells must share a table's extra height in person.
          if !self.exact && inputs.run_mode == RunMode::PerformLayout {
            if let Some(state) = self.slots[index]
              .cold
              .as_mut()
              .and_then(|cold| cold.grid.as_mut())
            {
              state.heights[1].clear();
            }
            for item in items.iter().filter(|item| item.run) {
              let stand = self.slots[item.node]
                .state
                .as_ref()
                .unwrap()
                .downcast_ref::<crate::StandIn>()
                .unwrap();
              stand.missed.set(stand.missed.get() | 8);
              self.guesses += 1;
            }
          }
          lanes.clear();
          lanes.resize(rows.len(), 0);
          for ((_, height), &lane) in table.rows.iter().zip(row_lanes.iter()) {
            if height.0 > 0. && lane < rows.len() {
              lanes[lane] = 1;
            }
          }
          for (item, cell) in items.iter().zip(cells.iter()) {
            let mark = &mut lanes[cell[1].min(rows.len() - 1)];
            if item.flags & GridItem::CAPTION != 0 {
              *mark = 2;
            } else if cell[3] == 1
              && matches!(self.slots[item.node].style.min_size.height, Length::Px(_))
            {
              *mark = (*mark).max(1);
            }
          }
          let all = !lanes.contains(&0);
          let open = |i: &usize| lanes[*i] == 0 || all && lanes[*i] == 1;
          let (count, total) = (0..rows.len())
            .filter(open)
            .fold((0., 0.), |(count, total), i| (count + 1., total + rows[i]));
          for i in (0..rows.len()).filter(open) {
            rows[i] += match total > 0. {
              true => free * rows[i] / total,
              false => free / count,
            };
          }
        }
      }
      // Like Chrome, the rows size again in a definite height: the min-height or max-height of the grid when they
      // leave it, or the height that flexible rows below `1fr` first gave the grid, so `0.5fr` takes half of it.
      if axis == 1 && space.is_none() && table.is_none() {
        let fixed = |value: Length, size: Option<f32>| {
          size
            .filter(|_| matches!(value, Length::Px(_)))
            .map(|size| size - edges.height)
        };
        let least = fixed(styled.min_size.height, min.height);
        let most = fixed(styled.max_size.height, max.height);
        let factors: f32 = (definitions[1].iter())
          .filter_map(|track| match track.1 {
            Flex(factor) => Some(factor),
            _ => None,
          })
          .sum();
        let used = sizes[1].iter().sum::<f32>() + sizes[1].len().saturating_sub(1) as f32 * gap[1];
        height = match (least, most) {
          (Some(least), _) if used < least => Some(least),
          (_, Some(most)) if factors > 0. && used > most => Some(most.max(least.unwrap_or(0.))),
          _ if factors > 0. && factors < 1. => Some(used),
          _ => None,
        };
        if height.is_some() {
          space = height;
          sizes[1].clear();
          sizes[1].extend_from_slice(size(
            &definitions[1],
            contributions,
            gap[1],
            space,
            stretch,
            false,
            true,
            scratch_tracks,
          ));
        }
      }
      let tracks = &mut sizes[axis];
      if let Some(space) = space
        && !tracks.is_empty()
      {
        let count = tracks.len() as f32;
        let free = space - tracks.iter().sum::<f32>() - (count - 1.) * gap[axis];
        let (offset, extra) = match content {
          _ if free < 0. && grid.safe[axis] => (0., 0.),
          Some(AlignContent::Center) => (free / 2., 0.),
          Some(AlignContent::End | AlignContent::FlexEnd) => (free, 0.),
          Some(AlignContent::SpaceBetween) if free > 0. && count > 1. => (0., free / (count - 1.)),
          Some(AlignContent::SpaceAround) if free > 0. => (free / count / 2., free / count),
          Some(AlignContent::SpaceEvenly) if free > 0. => {
            (free / (count + 1.), free / (count + 1.))
          }
          Some(AlignContent::SpaceAround | AlignContent::SpaceEvenly) => (free / 2., 0.),
          _ => (0., 0.),
        };
        offsets[axis] = offset;
        used_gap[axis] += extra;
      }
      // Like Chrome, the widest content of a table makes room for the share of its percent columns, and
      // columns of 100% with others beside them make it as wide as it can be.
      if axis == 0 && available[0].is_none() && percents.iter().any(|&percent| percent > 0.) {
        let rest: f32 = (tracks.iter().zip(percents.iter()))
          .filter(|(_, percent)| **percent == 0.)
          .map(|(size, _)| size)
          .sum();
        let total: f32 = percents.iter().sum();
        let width = (tracks.iter().zip(percents.iter()))
          .filter(|(_, percent)| **percent > 0.)
          .map(|(size, percent)| size / percent)
          .fold(rest, f32::max);
        let width = match total < 1. {
          true => width.max(rest / (1. - total)),
          false if rest > 0. => 1e6,
          false => width,
        };
        let grow = match total < 1. && rest > 0. {
          true => width * (1. - total) / rest,
          false => 1.,
        };
        for (size, percent) in tracks.iter_mut().zip(percents.iter()) {
          *size = match *percent > 0. {
            true => size.max(percent * width),
            false => *size * grow,
          };
        }
      }
      if axis == 0 && horizontal {
        let extent =
          sizes[0].iter().sum::<f32>() + sizes[0].len().saturating_sub(1) as f32 * used_gap[0];
        let width = (extent + edges.width)
          .maybe_clamp(min.width, max.width)
          .max(edges.width);
        // As below, the sum of the columns that fill a width can be a bit over it.
        let width = outer
          .width
          .map_or(width, |outer| match width > outer + 1e-3 {
            true => width,
            false => outer,
          });
        return LayoutOutput::from_outer_size(taffy::Size { width, height: 0. });
      }
    }
    let extents = [0, 1].map(|axis| {
      sizes[axis].iter().sum::<f32>() + sizes[axis].len().saturating_sub(1) as f32 * used_gap[axis]
    });
    let rows = height.unwrap_or(extents[1]);
    let outer = taffy::Size {
      width: outer.width.unwrap_or_else(|| {
        (block.unwrap_or(extents[0]) + edges.width)
          .maybe_clamp(min.width, max.width)
          .max(edges.width)
      }),
      height: (outer
        .height
        .filter(|_| table.is_none_or(|table| table.anonymous)))
      .unwrap_or_else(|| {
        (rows + edges.height)
          .maybe_clamp(min.height, max.height.filter(|_| table.is_none()))
          .max(edges.height)
      }),
    };
    if inputs.run_mode != RunMode::PerformLayout {
      return LayoutOutput::from_outer_size(outer);
    }
    // Like Chrome, percentages of rows and of the row gap count as `auto` for the height of the grid, and then
    // resolve against that height for the layout. So the layout is the one at that height.
    let relative = |length: Length| !matches!(length, Length::Px(_) | Length::Auto);
    let relative = |tracks: &[Track]| {
      (tracks.iter()).any(|track| {
        [track.min, track.max]
          .iter()
          .any(|size| matches!(*size, TrackSize::Length(length) | TrackSize::FitContent(length) if relative(length)))
      })
    };
    let rows = &grid.axes[1];
    if available[1].is_none()
      && table.is_none()
      && shared[1].is_none()
      && (relative(&rows.tracks)
        || relative(&rows.auto)
        || rows
          .repeat
          .as_ref()
          .is_some_and(|repeat| relative(&repeat.tracks))
        || !matches!(styled.gap.height, Length::Px(_) | Length::Auto))
    {
      let inputs = LayoutInput {
        known_dimensions: taffy::Size {
          width: Some(outer.width),
          height: Some(outer.height),
        },
        known_dimensions_are_definite: taffy::Size {
          width: true,
          height: true,
        },
        ..inputs
      };
      return self.lay_out_grid(node, inputs, scratch, None);
    }
    starts(&sizes[1], &mut lines[1]);
    let extent = block.unwrap_or(extents[0] + offsets[0] * 2.);
    let origin = [border.left + padding.left, border.top + padding.top];
    // A caption gives its table no baseline. The first row gives the first baseline, from its first item that
    // aligns on its first baseline, or else from its first item. The last row gives the last one the same way, from
    // its last item.
    let rows_of = (items.iter().zip(cells.iter()))
      .filter(|(item, _)| item.flags & GridItem::CAPTION == 0)
      .map(|(_, cell)| [cell[1], cell[1] + cell[3]]);
    let [top, bottom] = rows_of.fold(
      [None, None],
      |[top, bottom]: [Option<usize>; 2], [start, end]| {
        [
          Some(top.map_or(start, |top| top.min(start))),
          Some(bottom.map_or(end, |bottom| bottom.max(end))),
        ]
      },
    );
    let pick = |last: bool| {
      (items.iter().zip(cells.iter()).enumerate())
        .filter(|(_, (item, cell))| {
          let row = if last {
            Some(cell[1] + cell[3]) == bottom
          } else {
            Some(cell[1]) == top
          };
          item.flags & GridItem::CAPTION == 0 && row
        })
        .min_by_key(|(_, (item, cell))| {
          let column = if last { usize::MAX - cell[0] } else { cell[0] };
          (item.baseline != Some(last), column)
        })
        .map(|(i, _)| i)
    };
    let [first, last] = [pick(false), pick(true)];
    let mut baselines = taffy::Baselines::NONE;
    let mut captions = [0f32; 2];
    let mut candidates = taffy::OofCandidates::new();
    for (i, (item, cell)) in items.iter().zip(cells.iter()).enumerate() {
      let child = item.node;
      let [y, area] = area(&lines[1], offsets[1], used_gap[1], cell[1], cell[3]);
      let [x, column, width, measured] = boxes[i];
      let taffy = self.slots[child].taffy();
      let room = taffy::Size {
        width: Some(column),
        height: Some(area),
      };
      let margin = taffy.margin.resolve_or_zero(Some(column), calc);
      let adjust = super::adjust(taffy, Some(column));
      let [least, most] = [taffy.min_size, taffy.max_size]
        .map(|size| size.maybe_resolve(room, calc).maybe_add(adjust));
      let (inset, relative) = (taffy.inset, taffy.position == taffy::Position::Relative);
      let child_padding = taffy.padding.resolve_or_zero(Some(column), calc);
      let child_border = taffy.border.resolve_or_zero(Some(column), calc);
      let sizing = self.slots[child].style.sizing.clone();
      let caption = item.flags & GridItem::CAPTION != 0;
      let fraction = item.align[1];
      let stretched = match table {
        Some(_) => !caption,
        None => fraction.is_none() && item.auto[1] || item.flags & GridItem::STRETCH_HEIGHT != 0,
      };
      let margins = margin.top + margin.bottom;
      let known = if stretched {
        // A min-height of a content keyword keeps the content height in a smaller row.
        let outer = match item.flags & GridItem::CONTENT_MIN_HEIGHT {
          0 => area,
          _ => area.max(measured),
        };
        Some(outer - margins)
      } else if let (None, true, Some(size)) = (
        fraction,
        item.flags & GridItem::AREA_HEIGHT != 0,
        (sizing.as_deref()).and_then(|sizing| sizing.height.as_ref()),
      ) {
        // As in Chrome, the `auto` of a stretched item in `calc-size()` is the height of its area.
        Some(size((area - margins).max(0.) / scale) * scale)
      } else {
        None
      };
      let known = match item.subgrid[1] {
        true => Some((area - margins).max(0.)),
        false => known.map(|height| height.maybe_clamp(least.height, most.height).max(0.)),
      };
      let inner = match item.subgrid[0] {
        true => (width - margin.left - margin.right).max(0.),
        false => (width - margin.left - margin.right)
          .maybe_clamp(least.width, most.width)
          .max(0.),
      };
      if item.subgrid[1] {
        let share = Share {
          count: cell[3],
          sizes: Some(&sizes[1][cell[1]..cell[1] + cell[3]]),
          gap: used_gap[1],
          names: &names[1],
          areas: &grid.axes[1].names[..usize::from(grid.axes[1].area_names)],
          first: cell[1],
          rtl,
          baselines: tallest
            .get(cell[1] * 2..(cell[1] + cell[3]) * 2)
            .unwrap_or_default(),
        };
        self.inherit(child, 1, share);
      }
      // A cell moves its content to the baseline of its row, and keeps filling the row.
      let lift = match table {
        Some(_) if item.baseline.is_some() => shims.get(i).copied().unwrap_or(0.),
        _ => 0.,
      };
      self.lift(child, lift);
      let mut output = self.compute_child_layout(
        NodeId::from(child),
        input(
          taffy::Size {
            width: Some(inner),
            height: known,
          },
          room,
          taffy::Size {
            width: Space::Definite(inner),
            height: Space::Definite((area - margins).max(0.)),
          },
          RunMode::PerformLayout,
          RequestedAxis::Both,
        ),
      );
      let height = output.size.height + margins;
      let y = match caption {
        true if item.flags & GridItem::BOTTOM != 0 => y - gap[1] + outside[2],
        true => y - outside[0],
        false => y,
      };
      if caption && !anonymous {
        captions[usize::from(item.flags & GridItem::BOTTOM != 0)] += height;
      }
      let shim = shims.get(i).copied().unwrap_or(0.) - lift;
      let y = y
        + (area - height) * fraction.unwrap_or(0.)
        + if item.baseline == Some(true) {
          -shim
        } else {
          shim
        };
      let x = if rtl { extent - x - width } else { x };
      let location = taffy::Point {
        x: origin[0] + x + margin.left,
        y: origin[1] + y + margin.top,
      };
      // Like Chrome, a row without cells on a baseline has its baseline at the bottom of the content of a cell.
      if first == Some(i) || last == Some(i) {
        let own = match table {
          Some(_) if item.baseline.is_none() => {
            let bottom = output.size.height - child_padding.bottom - child_border.bottom;
            taffy::Baselines {
              first: Some(bottom),
              last: Some(bottom),
            }
          }
          Some(_) if !anonymous => {
            let base = output
              .baselines
              .first
              .unwrap_or_else(|| self.content_bottom(child, column));
            taffy::Baselines {
              first: Some(base + lift),
              last: Some(output.baselines.last.unwrap_or(base) + lift),
            }
          }
          _ => taffy::Baselines {
            first: output.baselines.first.map(|base| base + lift),
            last: output.baselines.last.map(|base| base + lift),
          },
        };
        if first == Some(i) {
          baselines.first = Some(location.y + own.first.unwrap_or(output.size.height));
        }
        if last == Some(i) {
          baselines.last = Some(location.y + own.last.unwrap_or(output.size.height));
        }
      }
      let shift = |start: taffy::LengthPercentageAuto, end: taffy::LengthPercentageAuto, basis| {
        let [start, end] = [start, end].map(|side| side.maybe_resolve(Some(basis), calc));
        start.or(end.map(|end| -end)).unwrap_or(0.)
      };
      let location = match relative {
        true => taffy::Point {
          x: location.x
            + match rtl {
              true => -shift(inset.right, inset.left, column),
              false => shift(inset.left, inset.right, column),
            },
          y: location.y + shift(inset.top, inset.bottom, area),
        },
        false => location,
      };
      self.set_unrounded_layout(
        NodeId::from(child),
        &Layout {
          location,
          size: output.size,
          padding: child_padding,
          border: child_border,
          margin,
          ..Layout::with_order(i as u32)
        },
      );
      let mut inner = output.oof_candidates.take();
      if !inner.is_empty() {
        inner.translate(location);
        candidates.append(&mut inner);
      }
    }
    let direction = match rtl {
      true => taffy::Direction::Rtl,
      false => taffy::Direction::Ltr,
    };
    for (order, &child) in children.iter().enumerate() {
      let slot = &self.slots[usize::from(child)];
      let (own, taffy) = (&slot.style, slot.taffy());
      if taffy.display == taffy::Display::None {
        self.set_unrounded_layout(child, &Layout::with_order(order as u32));
        self.compute_child_layout(
          child,
          input(
            taffy::Size::NONE,
            taffy::Size::NONE,
            taffy::Size {
              width: Space::MaxContent,
              height: Space::MaxContent,
            },
            RunMode::PerformLayout,
            RequestedAxis::Both,
          ),
        );
        continue;
      }
      if taffy.position != taffy::Position::Absolute {
        continue;
      }
      // The border box of a table without its captions, where its background and borders paint.
      if table.is_some() && own.grid_cell().flags & GridItem::FRAME != 0 {
        let size = taffy::Size {
          width: outer.width,
          height: (outer.height - captions[0] - captions[1]).max(0.),
        };
        let border = taffy.border.resolve_or_zero(Some(size.width), calc);
        self.compute_child_layout(
          child,
          input(
            size.map(Some),
            size.map(Some),
            size.map(Space::Definite),
            RunMode::PerformLayout,
            RequestedAxis::Both,
          ),
        );
        self.set_unrounded_layout(
          child,
          &Layout {
            location: taffy::Point {
              x: 0.,
              y: captions[0],
            },
            size,
            border,
            ..Layout::with_order(order as u32)
          },
        );
        continue;
      }
      // Like Chrome, the grid lines of an absolute box make its containing block, and a line that is `auto` or
      // outside the grid is the padding edge. A box whose containing block is further out takes its static place
      // in the content box.
      let escape = own.escape & Escape::PLACED;
      let contained = escape != 0 && styled.contains & escape != 0;
      let ends = [
        [border.left, outer.width - border.right],
        [border.top, outer.height - border.bottom],
      ];
      let mut room = match contained {
        true => ends,
        false => [
          [origin[0], outer.width - border.right - padding.right],
          [origin[1], outer.height - border.bottom - padding.bottom],
        ],
      };
      for axis in (0..2).filter(|_| contained) {
        let own = own.grid_cell().lines[axis];
        let gap = used_gap[axis];
        // The lines before `auto-fit` dropped tracks, and their lines after it.
        let count = placed_count[axis];
        let tracks = sizes[axis].len();
        // A line as a start is the start of the track after it, and as an end the end of the track before it.
        let edge = |line: usize, start: bool| {
          let line = remap[axis].get(line).copied().unwrap_or(line).min(tracks);
          let gaps = if start && line < tracks {
            line
          } else {
            line.saturating_sub(1)
          };
          offsets[axis] + lines[axis][line] + gaps as f32 * gap
        };
        let (line, span) = placement(own, &names[axis], explicit[axis]);
        // Each line resolves on its own, and a line outside the grid, also before it, is `auto`.
        let side = |at: usize| {
          match own[at] {
            GridLine::Auto => None,
            GridLine::Line(n) if n < 0 && explicit[axis] as isize + 1 + isize::from(n) < 0 => None,
            GridLine::Span(_) | GridLine::SpanName(..) => line.map(|line| line + [0, span][at]),
            other => placement([other, GridLine::Auto], &names[axis], explicit[axis]).0,
          }
          .filter(|&line| line <= count)
        };
        let [first, last] = match [side(0), side(1)] {
          [Some(first), Some(last)] if first == last => [Some(first), None],
          [Some(first), Some(last)] => [Some(first.min(last)), Some(first.max(last))],
          sides => sides,
        };
        let [first, last] = [
          first.map(|line| edge(line, true)),
          last.map(|line| edge(line, false)),
        ];
        let [start, end] = match (axis, rtl) {
          (0, true) => {
            let right = outer.width - border.right - padding.right;
            [
              last.map(|last| right - last),
              first.map(|first| right - first),
            ]
          }
          _ => [first, last].map(|side| side.map(|side| origin[axis] + side)),
        };
        room[axis][0] = start.unwrap_or(ends[axis][0]);
        room[axis][1] = end.unwrap_or(ends[axis][1]).max(room[axis][0]);
      }
      let align = |value: Option<AlignItems>| match value {
        Some(AlignItems::Center | AlignItems::SafeCenter) => taffy::AlignItems::CENTER,
        Some(AlignItems::FlexEnd | AlignItems::SafeFlexEnd) => taffy::AlignItems::END,
        _ => taffy::AlignItems::START,
      };
      let line = |[start, end]: [f32; 2]| taffy::Line { start, end };
      let candidate = taffy::OofCandidate {
        node: child,
        order: order as u32,
        position: taffy.position,
        static_position: taffy::Point {
          x: taffy::AxisStaticPosition::from_alignment(
            align(own.justify_self.or(grid.justify_items)),
            line(room[0]),
            rtl,
          ),
          y: taffy::AxisStaticPosition::from_alignment(
            align(own.align_self.or(styled.align_items)),
            line(room[1]),
            false,
          ),
        },
      };
      if !contained {
        candidates.push(candidate);
        continue;
      }
      let mut claims = taffy::CoreStyle::is_containing_block(self.slots[index].taffy());
      (claims.absolute, claims.fixed) = (true, true);
      let area = taffy::OofPositioningArea {
        size: taffy::Size {
          width: room[0][1] - room[0][0],
          height: room[1][1] - room[1][0],
        },
        offset: taffy::Point {
          x: room[0][0],
          y: room[1][0],
        },
      };
      let mut result =
        taffy::compute_oof_layout_for_area(self, node, &[candidate], area, direction, claims);
      candidates.append(&mut result.unclaimed);
    }
    let state = self.slots[index].cold_mut().grid.get_or_insert_default();
    let tracks = Rc::make_mut(&mut state.tracks);
    tracks.areas.clear();
    tracks
      .areas
      .extend(
        (items.iter().zip(boxes.iter()).zip(cells.iter())).map(|((item, place), cell)| {
          let [_, height] = area(&lines[1], offsets[1], used_gap[1], cell[1], cell[3]);
          (item.node as u32, [place[1] / scale, height / scale])
        }),
      );
    tracks.areas.sort_unstable_by_key(|&(node, _)| node);
    let [x, width] = area(&lines[0], offsets[0], used_gap[0], 0, sizes[0].len());
    let x = origin[0] + if rtl { extent - x - width } else { x };
    tracks.rows.clear();
    tracks.rows.extend(row_lanes.iter().map(|&lane| {
      let [y, height] = area(&lines[1], offsets[1], used_gap[1], lane, 1);
      [x, origin[1] + y, width, height].map(|value| value / scale)
    }));
    // Like Chrome, the tracks that `auto-fit` dropped count as 0.
    for axis in 0..2 {
      tracks.sizes[axis].clear();
      match remap[axis].len() {
        0 => tracks.sizes[axis].extend(sizes[axis].iter().map(|size| size / scale)),
        lines => tracks.sizes[axis].extend((1..lines).map(|line| {
          let [from, to] = [remap[axis][line - 1], remap[axis][line]];
          if to > from {
            sizes[axis][from] / scale
          } else {
            0.
          }
        })),
      }
    }
    tracks.gaps = used_gap.map(|gap| gap / scale);
    tracks.offsets = offsets.map(|offset| offset / scale);
    tracks.captions = captions.map(|caption| caption / scale);
    tracks.repeats = [0, 1].map(|axis| {
      let own = &grid.axes[axis];
      (own.repeat.as_deref())
        .filter(|repeat| shared[axis].is_none() && !repeat.tracks.is_empty())
        .map_or(0, |repeat| {
          ((expanded[axis] - own.tracks.len().min(4096)) / repeat.tracks.len()) as u16
        })
    });
    let mut output = finish(outer, border, contain, baselines.first);
    if !contain.suppresses_baseline() {
      output.baselines.last = baselines.last;
    }
    output.oof_candidates = candidates;
    output
  }
}
