use super::grid::{Sized, Sizing::*, expand, placement, size};
use super::*;
use crate::{
  GridAxis, GridItem, GridLine, GridStyle, GridTable, Length, Node, Track, TrackSize, node, px,
};

fn fixed(size: f32) -> Track {
  let size = TrackSize::Length(px(size).into());
  Track {
    min: size,
    max: size,
  }
}

fn track(size: TrackSize) -> Track {
  Track {
    min: size,
    max: size,
  }
}

fn fr(factor: f32) -> Track {
  track(TrackSize::Fr(factor))
}

fn axis(tracks: Vec<Track>) -> GridAxis {
  GridAxis {
    tracks,
    ..GridAxis::default()
  }
}

fn grid(style: GridStyle) -> Node {
  let mut grid = node().id(1usize).grid();
  grid.style().grid = Some(Rc::new(style));
  grid
}

fn columns(columns: Vec<Track>, rows: Vec<Track>) -> GridStyle {
  GridStyle {
    axes: [axis(columns), axis(rows)],
    ..GridStyle::default()
  }
}

fn grid_cell(item: &mut Node) -> &mut crate::GridCell {
  Rc::make_mut(item.style().cell.get_or_insert_default())
}

fn cell(mut item: Node, columns: [GridLine; 2], rows: [GridLine; 2]) -> Node {
  grid_cell(&mut item).lines = [columns, rows];
  item
}

// A cell of a table in the row of node `row`, with a width.
fn row_cell(mut item: Node, row: u32, width: crate::CellWidth) -> Node {
  let cell = grid_cell(&mut item);
  (cell.table, cell.width) = ([row, 1], width);
  item
}

fn px_width(width: f32) -> crate::CellWidth {
  crate::CellWidth::Px(width.to_bits())
}

fn line(n: i16) -> GridLine {
  GridLine::Line(n)
}

fn span(n: u16) -> GridLine {
  GridLine::Span(n)
}

const AUTO: [GridLine; 2] = [GridLine::Auto; 2];

// A box whose min-content width is its widest child and whose max-content width is the sum of its children.
fn words(id: usize, widths: &[f32]) -> Node {
  node()
    .id(id)
    .flex()
    .flex_wrap()
    .children(widths.iter().map(|&width| node().w(px(width)).h(px(10.))))
}

// Lays out a page of `width` with the grid in it, then again without caches, like the debug oracle of layout.
fn lay_out(tree: &mut Tree, child: Node, width: f32) {
  let viewport = crate::size(px(width), px(600.));
  tree.begin(1., 0);
  let root = tree
    .commit_root(node().id(0usize).child(child).into(), viewport, 1.)
    .unwrap();
  let mut layout = layout_tree(tree, width);
  let space = taffy::Size {
    width: taffy::AvailableSpace::Definite(width),
    height: taffy::AvailableSpace::Definite(600.),
  };
  taffy::compute_root_layout(&mut layout, root, space);
  let kept: Vec<_> = (layout.slots.iter_mut())
    .map(|slot| (mem::take(&mut slot.cache), slot.layout))
    .collect();
  layout.exact = true;
  crate::trace::muted(|| taffy::compute_root_layout(&mut layout, root, space));
  for (index, (slot, (cache, old))) in layout.slots.iter_mut().zip(kept).enumerate() {
    let now = (slot.layout.location, slot.layout.size);
    assert!(
      !slot.live || now == (old.location, old.size),
      "box {index} was at {:?} {:?}, a fresh layout places it at {now:?}",
      old.location,
      old.size,
    );
    slot.cache = cache;
  }
}

fn layout_tree(tree: &mut Tree, width: f32) -> LayoutTree<'_> {
  LayoutTree {
    slots: &mut tree.slots,
    window: None,
    grids: &mut tree.grids,
    scale: 1.,
    exact: false,
    floats: Vec::new(),
    shaped_floats: false,
    ceiling: f32::NEG_INFINITY,
    reach: f32::NEG_INFINITY,
    prune_below: f32::INFINITY,
    origin: [0.; 2],
    natural: false,
    naturals: Vec::new(),
    contributing: false,
    guesses: 0,
    active: false,
    joined: false,
    hung: Vec::new(),
    baseline_items: Default::default(),
    rows: Default::default(),
    viewport: [width, 600.],
    roomed: Vec::new(),
  }
}

fn laid_out(child: Node, width: f32) -> Tree {
  let mut tree = Tree::default();
  lay_out(&mut tree, child, width);
  tree
}

// The border box of a box in its parent: x, y, width, height.
fn place(tree: &Tree, id: usize) -> [f32; 4] {
  let layout = tree.slots[tree.index(id.into()).unwrap() as usize].layout;
  [
    layout.location.x,
    layout.location.y,
    layout.size.width,
    layout.size.height,
  ]
}

fn tracks(tree: &Tree) -> [Vec<f32>; 2] {
  tree.tracks(1usize).unwrap().sizes.clone()
}

fn round(sizes: Vec<f32>, by: f32) -> Vec<f32> {
  sizes
    .into_iter()
    .map(|size| (size * by).round() / by)
    .collect()
}

#[test]
fn a_grid_without_a_template_places_its_items_in_rows() {
  let mut tree = Tree::default();
  for (container, offset) in [
    (node().flex(), [25., 0.]),
    (node().grid(), [0., 12.]),
    (node().flex(), [25., 0.]),
  ] {
    let container = container
      .id(1usize)
      .child(node().id(2usize).w(px(25.)).h(px(12.)))
      .child(node().id(3usize).w(px(15.)).h(px(8.)));
    lay_out(&mut tree, container, 100.);
    assert_eq!(place(&tree, 3)[..2], offset);
  }
}

#[test]
fn items_of_one_track_size_tracks_of_every_kind() {
  let tracks = [
    (Auto, Auto),
    (MinContent, MaxContent),
    (Fixed(10.), Auto),
    (Auto, FitContent(30.)),
    (MaxContent, MaxContent),
    (Auto, Fixed(20.)),
    (MinContent, Auto),
  ];
  let items = [
    (0, 1, [5., 5., 50.]),
    (0, 1, [12., 12., 20.]),
    (1, 1, [8., 8., 40.]),
    (2, 1, [3., 3., 25.]),
    (3, 1, [6., 6., 45.]),
    (4, 1, [7., 9., 33.]),
    (5, 1, [15., 15., 60.]),
    (6, 1, [4., 4., 70.]),
    (2, 2, [30., 30., 90.]),
  ];
  let sized = |available, stretch, table| {
    round(
      size(
        &tracks,
        &items,
        2.,
        available,
        stretch,
        table,
        false,
        &mut Default::default(),
      )
      .to_vec(),
      1000.,
    )
  };
  assert_eq!(
    sized(None, true, false),
    [50., 40., 25., 78., 33., 60., 70.]
  );
  assert_eq!(
    sized(Some(150.), false, false),
    [18.6, 14.6, 16.6, 24.6, 33., 20., 10.6]
  );
  assert_eq!(
    sized(Some(150.), true, true),
    [18.398, 13.388, 18.082, 20.02, 33., 20., 15.112]
  );
  assert_eq!(
    sized(Some(400.), false, false),
    [50., 40., 58., 30., 33., 20., 70.]
  );
  assert_eq!(
    sized(Some(400.), true, false),
    [79., 40., 87., 30., 33., 20., 99.]
  );
}

fn sized(
  template: &[Track],
  items: &[(usize, usize, [f32; 3])],
  gap: f32,
  available: Option<f32>,
) -> Vec<f32> {
  let (list, _) = expand_all(template, available, gap);
  let mut scratch = Default::default();
  let sizes = size(
    &list,
    items,
    gap,
    available,
    true,
    false,
    false,
    &mut scratch,
  );
  round(sizes.to_vec(), 100.)
}

fn expand_all(
  template: &[Track],
  available: Option<f32>,
  gap: f32,
) -> (Vec<Sized>, Option<(usize, usize)>) {
  let axis = axis(template.to_vec());
  let (mut list, mut names) = (Vec::new(), Vec::new());
  let fit = expand(
    &axis,
    available,
    available.map(|room| (room, false)),
    gap,
    1.,
    &[],
    &mut list,
    &mut names,
  );
  (list, fit)
}

#[test]
fn flexible_tracks_share_space_equally_regardless_of_content() {
  let items = [
    (0, 1, [5., 5., 5.]),
    (1, 1, [5., 5., 5.]),
    (2, 1, [20., 20., 40.]),
  ];
  assert_eq!(sized(&[fr(1.); 3], &items, 4., Some(160.)), [50.67; 3]);
  let minmax = Track {
    min: TrackSize::Length(px(50.).into()),
    max: TrackSize::Fr(1.),
  };
  assert_eq!(
    sized(&[minmax, fr(1.)], &items[..2], 4., Some(160.)),
    [78., 78.]
  );
  assert_eq!(
    sized(&[fixed(40.), fr(1.), fr(2.)], &[], 0., Some(160.)),
    [40., 40., 80.]
  );
}

#[test]
fn flexible_tracks_never_shrink_below_their_minimum_contribution() {
  let items = [(0, 1, [80., 80., 120.])];
  assert_eq!(sized(&[fr(1.); 2], &items, 0., Some(100.)), [80., 20.]);
  let zero = Track {
    min: TrackSize::Length(px(0.).into()),
    max: TrackSize::Fr(1.),
  };
  assert_eq!(sized(&[zero, fr(1.)], &items, 0., Some(100.)), [50., 50.]);
}

#[test]
fn auto_tracks_take_max_content_before_flexible_tracks() {
  let items = [(0, 1, [30., 30., 70.]), (1, 1, [10., 10., 20.])];
  let auto = track(TrackSize::Auto);
  assert_eq!(sized(&[auto, fr(1.)], &items, 4., Some(160.)), [70., 86.]);
  assert_eq!(sized(&[auto, auto], &items, 0., Some(200.)), [125., 75.]);
  assert_eq!(
    sized(
      &[track(TrackSize::MinContent), fr(1.)],
      &items,
      0.,
      Some(160.)
    ),
    [30., 130.]
  );
  assert_eq!(
    sized(&[track(TrackSize::MaxContent); 2], &items, 0., Some(10.)),
    [70., 20.]
  );
}

#[test]
fn fit_content_clamps_growth_limits() {
  let fit = track(TrackSize::FitContent(px(50.).into()));
  assert_eq!(
    sized(&[fit, fr(1.)], &[(0, 1, [20., 20., 80.])], 0., Some(200.)),
    [50., 150.]
  );
  assert_eq!(
    sized(&[fit, fr(1.)], &[(0, 1, [20., 20., 30.])], 0., Some(200.)),
    [30., 170.]
  );
  // A limit that needs a definite size it doesn't have is `max-content`.
  let percent = track(TrackSize::FitContent(Length::Fraction(0.5)));
  assert_eq!(expand_all(&[percent], None, 0.).0, [(Auto, MaxContent)]);
}

#[test]
fn spanning_items_grow_the_tracks_they_cross() {
  let items = [(0, 2, [10., 10., 104.]), (0, 1, [20., 20., 20.])];
  let auto = track(TrackSize::Auto);
  assert_eq!(sized(&[auto; 2], &items[..1], 4., None), [50., 50.]);
  assert_eq!(sized(&[auto; 2], &items, 4., None), [20., 80.]);
  assert_eq!(
    sized(&[fixed(40.), auto], &[(0, 2, [100., 100., 100.])], 0., None),
    [40., 60.]
  );
}

#[test]
fn indefinite_flexible_tracks_use_the_largest_fraction() {
  let items = [(0, 1, [10., 10., 30.]), (1, 1, [10., 10., 30.])];
  assert_eq!(sized(&[fr(1.), fr(2.)], &items, 0., None), [30., 60.]);
  assert_eq!(
    sized(
      &[fr(1.); 2],
      &[(0, 1, [0., 0., 20.]), (1, 1, [0., 0., 50.])],
      0.,
      None
    ),
    [50., 50.]
  );
}

#[test]
fn min_content_sizing_keeps_base_sizes() {
  let items = [(0, 1, [30., 30., 70.]), (1, 1, [10., 10., 20.])];
  assert_eq!(
    sized(&[track(TrackSize::Auto), fr(1.)], &items, 0., Some(0.)),
    [30., 10.]
  );
}

#[test]
fn auto_repeat_fills_the_available_space() {
  let repeat = |tracks: Vec<Track>, at: u16, fit: bool| {
    Some(Box::new(crate::AutoRepeat {
      at,
      tracks,
      names: Vec::new(),
      before: 0,
      fit,
    }))
  };
  let expanded = |axis: &GridAxis, available, gap| {
    let (mut list, mut names) = (Vec::new(), Vec::new());
    let fit = expand(
      axis,
      available,
      available.map(|room| (room, false)),
      gap,
      1.,
      &[],
      &mut list,
      &mut names,
    );
    (list, fit)
  };
  let fill = GridAxis {
    repeat: repeat(
      vec![Track {
        min: TrackSize::Length(px(45.).into()),
        max: TrackSize::Fr(1.),
      }],
      0,
      false,
    ),
    ..GridAxis::default()
  };
  let (list, fit) = expanded(&fill, Some(160.), 4.);
  assert_eq!((list.len(), fit), (3, None));
  let fitted = GridAxis {
    tracks: vec![fixed(40.), fixed(10.)],
    repeat: repeat(vec![fixed(50.)], 1, true),
    ..GridAxis::default()
  };
  let (list, fit) = expanded(&fitted, Some(200.), 0.);
  assert_eq!((list.len(), fit), (5, Some((1, 3))));
  assert_eq!(list[0], (Fixed(40.), Fixed(40.)));
  assert_eq!(list[4], (Fixed(10.), Fixed(10.)));
  let flexible = GridAxis {
    repeat: repeat(vec![fr(1.)], 0, false),
    ..GridAxis::default()
  };
  assert_eq!(expanded(&flexible, Some(160.), 0.).0.len(), 1);
  assert_eq!(expand_all(&vec![fixed(1.); 99999], None, 0.).0.len(), 4096);
  let percent = TrackSize::Length(Length::Fraction(0.25));
  assert_eq!(expand_all(&[track(percent)], None, 0.).0[0], (Auto, Auto));
}

#[test]
fn repeated_names_follow_their_repetitions() {
  // `[a] 10px [b] repeat(auto-fill, [c] 20px) [d] 5px [e]` in 60px: two repetitions.
  let axis = GridAxis {
    tracks: vec![fixed(10.), fixed(5.)],
    repeat: Some(Box::new(crate::AutoRepeat {
      at: 1,
      tracks: vec![fixed(20.)],
      names: vec![(3, 0)],
      before: 2,
      fit: false,
    })),
    names: vec![(1, 0), (2, 1), (4, 1), (5, 2)],
    ..GridAxis::default()
  };
  let (mut list, mut names) = (Vec::new(), Vec::new());
  expand(
    &axis,
    Some(60.),
    Some((60., false)),
    0.,
    1.,
    &[],
    &mut list,
    &mut names,
  );
  names.sort_unstable();
  assert_eq!(list.len(), 4);
  assert_eq!(names, [(1, 0), (2, 1), (3, 1), (3, 2), (4, 3), (5, 4)]);
}

#[test]
fn placement_resolves_numbers_names_and_spans() {
  let (a, b, c, start, end, h) = (1, 2, 3, 4, 5, 6);
  let mut names = vec![(a, 0), (b, 1), (c, 2), (start, 0), (end, 2)];
  names.sort_unstable();
  let name = |name: u32, area: u32| GridLine::Name { name, area, nth: 0 };
  assert_eq!(placement([name(b, 0), name(c, 0)], &names, 2), (Some(1), 1));
  assert_eq!(
    placement([name(h, start), name(h, end)], &names, 2),
    (Some(0), 2)
  );
  assert_eq!(placement([line(1), line(-1)], &names, 3), (Some(0), 3));
  assert_eq!(placement([span(2), GridLine::Auto], &names, 3), (None, 2));
  assert_eq!(placement([line(2), span(2)], &names, 3), (Some(1), 2));
  assert_eq!(placement([span(2), line(3)], &names, 3), (Some(0), 2));
  assert_eq!(
    placement([name(a, 0), GridLine::SpanName(c, 1)], &names, 3),
    (Some(0), 2)
  );
  let repeated = [(a, 0), (a, 1), (a, 3)];
  assert_eq!(
    placement([line(1), GridLine::SpanName(a, 2)], &repeated, 3),
    (Some(0), 3)
  );
  assert_eq!(
    placement([line(2), GridLine::SpanName(a, 2)], &repeated, 3),
    (Some(1), 3)
  );
  assert_eq!(
    placement([GridLine::SpanName(a, 2), line(4)], &repeated, 3),
    (Some(0), 3)
  );
  // Like Chrome, a name that no line has is the first line after the explicit grid.
  assert_eq!(
    placement([name(9, 0), GridLine::Auto], &names, 3),
    (Some(4), 1)
  );
  assert_eq!(placement([GridLine::Auto, span(3)], &names, 3), (None, 3));
  assert_eq!(
    placement([line(i16::MAX), GridLine::Auto], &names, 3),
    (Some(4095), 1)
  );
  assert_eq!(
    placement([line(1), span(u16::MAX)], &names, 3),
    (Some(0), 4096)
  );
  let nth = |nth: i16| GridLine::Name {
    name: c,
    area: 0,
    nth,
  };
  let mut repeated = vec![(c, 1), (c, 3), (c, 4)];
  repeated.sort_unstable();
  assert_eq!(
    placement([nth(2), GridLine::Auto], &repeated, 4),
    (Some(3), 1)
  );
  assert_eq!(
    placement([nth(-1), GridLine::Auto], &repeated, 4),
    (Some(4), 1)
  );
  assert_eq!(
    placement([nth(4), GridLine::Auto], &repeated, 4),
    (Some(5), 1)
  );
  // Like Chrome, a span to a name that no line has places an item without lines in one track, and from a line it
  // reaches the first line after the explicit grid.
  assert_eq!(
    placement([GridLine::SpanName(9, 2), GridLine::Auto], &names, 3),
    (None, 1)
  );
  assert_eq!(
    placement([line(3), GridLine::SpanName(9, 1)], &names, 3),
    (Some(2), 2)
  );
}

#[test]
fn fixed_tracks_place_items_in_order() {
  let style = columns(vec![fixed(30.), fixed(50.)], vec![fixed(20.)]);
  let items = (2usize..6).map(|id| node().id(id));
  let tree = laid_out(grid(style).children(items), 400.);
  assert_eq!(place(&tree, 2), [0., 0., 30., 20.]);
  assert_eq!(place(&tree, 3), [30., 0., 50., 20.]);
  // Implicit rows are `auto`, and stretched items without content are empty.
  assert_eq!(place(&tree, 4), [0., 20., 30., 0.]);
  assert_eq!(place(&tree, 5), [30., 20., 50., 0.]);
  assert_eq!(place(&tree, 1), [0., 0., 400., 20.]);
}

#[test]
fn flexible_columns_fill_the_width_and_rows_take_the_tallest_item() {
  let style = columns(vec![fr(1.), fr(3.)], Vec::new());
  let items = [node().id(2usize).h(px(15.)), node().id(3usize).h(px(40.))];
  let tree = laid_out(grid(style).children(items), 400.);
  assert_eq!(tracks(&tree), [vec![100., 300.], vec![40.]]);
  assert_eq!(place(&tree, 2), [0., 0., 100., 15.]);
  assert_eq!(place(&tree, 3), [100., 0., 300., 40.]);
}

#[test]
fn gaps_and_padding_move_the_tracks() {
  let style = columns(vec![fixed(30.); 2], vec![fixed(10.); 2]);
  let mut container = grid(style)
    .gap_x(px(5.))
    .gap_y(px(7.))
    .pl(px(3.))
    .pt(px(4.))
    .border(px(1.));
  container = container.children((2usize..6).map(|id| node().id(id)));
  let tree = laid_out(container, 400.);
  assert_eq!(place(&tree, 5), [1. + 3. + 35., 1. + 4. + 17., 30., 10.]);
  assert_eq!(place(&tree, 1)[3], 1. + 4. + 27. + 1.);
  // A percentage gap is 0 in the content sizes of a grid, and then resolves against the width they gave it.
  let mut fit = grid(columns(vec![fixed(30.); 2], Vec::new())).absolute();
  fit.style().gap.width = Length::Fraction(0.5);
  let tree = laid_out(fit.children((2usize..4).map(|id| node().id(id))), 400.);
  assert_eq!(place(&tree, 1)[2], 60.);
  assert_eq!(place(&tree, 3)[0], 60.);
}

#[test]
fn auto_placement_skips_occupied_cells() {
  let style = columns(vec![fixed(10.); 3], Vec::new());
  let items = [
    cell(
      node().id(2usize),
      [line(2), span(2)],
      [line(1), GridLine::Auto],
    ),
    node().id(3usize).h(px(5.)),
    cell(node().id(4usize), [span(2), GridLine::Auto], AUTO).h(px(5.)),
    node().id(5usize).h(px(5.)),
  ];
  let tree = laid_out(grid(style).children(items), 400.);
  assert_eq!(place(&tree, 2)[..3], [10., 0., 20.]);
  assert_eq!(place(&tree, 3)[..2], [0., 0.]);
  assert_eq!(place(&tree, 4)[..3], [0., 5., 20.]);
  assert_eq!(place(&tree, 5)[..2], [20., 5.]);
}

#[test]
fn column_flow_fills_columns_first() {
  let mut style = columns(Vec::new(), vec![fixed(10.); 2]);
  style.column_flow = true;
  style.axes[0].auto = vec![fixed(20.)];
  let tree = laid_out(
    grid(style).children((2usize..5).map(|id| node().id(id))),
    400.,
  );
  assert_eq!(place(&tree, 2)[..2], [0., 0.]);
  assert_eq!(place(&tree, 3)[..2], [0., 10.]);
  assert_eq!(place(&tree, 4)[..2], [20., 0.]);
  assert_eq!(tracks(&tree)[0], [20., 20.]);
}

#[test]
fn dense_packing_fills_holes_and_stays_bounded() {
  let mut style = columns(vec![fixed(10.); 3], Vec::new());
  style.dense = true;
  let wide = |id: usize| cell(node().id(id), [span(2), GridLine::Auto], AUTO).h(px(4.));
  let items = [wide(2), wide(3), node().id(4usize), node().id(5usize)];
  let tree = laid_out(grid(style).children(items), 400.);
  let corners: Vec<_> = (2usize..6)
    .map(|id| place(&tree, id)[..2].to_vec())
    .collect();
  assert_eq!(corners, [[0., 0.], [0., 4.], [20., 0.], [20., 4.]]);
  let mut style = columns(vec![fixed(1.); 4096], Vec::new());
  style.dense = true;
  let items =
    (2usize..3002).map(|id| cell(node().id(id), [span(4096), GridLine::Auto], AUTO).h(px(1.)));
  let tree = laid_out(grid(style).children(items), 5000.);
  assert!((2usize..3002).all(|id| place(&tree, id)[..3] == [0., (id - 2) as f32, 4096.]));
}

#[test]
fn names_and_areas_place_items() {
  // `[left] 20px [mid] 30px [right]` and an area `main` over the second column.
  let (left, mid, right, main, main_start, main_end) = (1, 2, 3, 4, 5, 6);
  let mut style = columns(vec![fixed(20.), fixed(30.)], vec![fixed(10.)]);
  style.axes[0].names = vec![
    (main_start, 1),
    (main_end, 2),
    (left, 0),
    (mid, 1),
    (right, 2),
  ];
  style.axes[0].areas = 2;
  let area = |name, area| GridLine::Name { name, area, nth: 0 };
  let items = [
    cell(
      node().id(2usize),
      [area(main, main_start), area(main, main_end)],
      AUTO,
    ),
    cell(node().id(3usize), [area(left, 0), area(mid, 0)], AUTO),
    cell(node().id(4usize), [area(mid, 0), GridLine::Auto], AUTO),
  ];
  let tree = laid_out(grid(style).children(items), 400.);
  assert_eq!(place(&tree, 2)[..3], [20., 0., 30.]);
  // The cursor of sparse placement passed the first column, so the item goes to the next row.
  assert_eq!(place(&tree, 3)[..3], [0., 10., 20.]);
  assert_eq!(place(&tree, 4)[..3], [20., 10., 30.]);
}

#[test]
fn negative_lines_count_from_the_end_of_the_explicit_grid() {
  let mut style = columns(vec![fixed(10.), fixed(20.), fixed(30.)], Vec::new());
  style.axes[0].auto = vec![fixed(5.)];
  let items = [
    cell(node().id(2usize), [line(-2), line(-1)], AUTO),
    cell(node().id(3usize), [line(4), GridLine::Auto], AUTO),
  ];
  let tree = laid_out(grid(style).children(items), 400.);
  assert_eq!(place(&tree, 2)[..3], [30., 0., 30.]);
  assert_eq!(place(&tree, 3)[..3], [60., 0., 5.]);
}

#[test]
fn auto_fill_repeats_fill_the_width_and_auto_fit_collapses_empty_tracks() {
  let repeat = |fit| {
    let mut style = columns(Vec::new(), Vec::new());
    style.axes[0].repeat = Some(Box::new(crate::AutoRepeat {
      at: 0,
      tracks: vec![Track {
        min: TrackSize::Length(px(50.).into()),
        max: TrackSize::Fr(1.),
      }],
      names: Vec::new(),
      before: 0,
      fit,
    }));
    grid(style).children((2usize..4).map(|id| node().id(id)))
  };
  let tree = laid_out(repeat(false), 220.);
  assert_eq!(tracks(&tree)[0], [55.; 4]);
  // Like Chrome, the used tracks list the dropped ones as 0.
  let tree = laid_out(repeat(true), 220.);
  assert_eq!(tracks(&tree)[0], [110., 110., 0., 0.]);
  assert_eq!(place(&tree, 3)[..3], [110., 0., 110.]);
}

#[test]
fn content_sizes_of_the_boxes_size_auto_columns() {
  let style = columns(
    vec![track(TrackSize::Auto), track(TrackSize::MinContent), fr(1.)],
    Vec::new(),
  );
  let items = [
    words(2, &[20., 30.]),
    words(3, &[25., 15.]),
    words(4, &[5.]),
  ];
  let tree = laid_out(grid(style).children(items), 200.);
  // The min-content column takes the widest word, and the `auto` column its max-content width first.
  assert_eq!(tracks(&tree), [vec![50., 25., 125.], vec![20.]]);
  assert_eq!(place(&tree, 3)[2..], [25., 20.]);
  assert_eq!(place(&tree, 2)[2..], [50., 20.]);
}

#[test]
fn grids_without_a_width_shrink_to_fit() {
  let style = || columns(vec![track(TrackSize::Auto), fr(1.)], Vec::new());
  let items = || [words(2, &[20., 30.]), words(3, &[10.])];
  // A flex item has the fit-content width of its grid.
  let row = node().flex().child(grid(style()).children(items()));
  let tree = laid_out(row, 400.);
  assert_eq!(place(&tree, 1)[2], 60.);
  // A flex item doesn't shrink below its min-content width, without a `min-width`.
  let narrow = |grid: Node| laid_out(node().flex().w(px(35.)).child(grid), 400.);
  let tree = narrow(grid(style()).children(items()));
  assert_eq!(place(&tree, 1)[2], 40.);
  let tree = narrow(grid(style()).min_w(px(0.)).children(items()));
  assert_eq!(place(&tree, 1)[2], 35.);
  assert_eq!(tracks(&tree)[0], [30., 10.]);
}

#[test]
fn percent_tracks_are_auto_without_a_definite_width() {
  let style = columns(
    vec![track(TrackSize::Length(Length::Fraction(0.5)))],
    Vec::new(),
  );
  let tree = laid_out(
    node()
      .flex()
      .child(grid(style.clone()).child(words(2, &[40.]))),
    400.,
  );
  assert_eq!(place(&tree, 1)[2], 40.);
  let tree = laid_out(grid(style).child(words(2, &[40.])), 400.);
  assert_eq!(tracks(&tree)[0], [200.]);
}

#[test]
fn scroll_containers_and_min_widths_set_the_minimum_contribution() {
  let style = || {
    columns(
      vec![Track {
        min: TrackSize::Auto,
        max: TrackSize::Length(px(10.).into()),
      }],
      Vec::new(),
    )
  };
  let tree = laid_out(grid(style()).child(words(2, &[80.])), 400.);
  assert_eq!(tracks(&tree)[0], [80.]);
  let tree = laid_out(
    grid(style()).child(words(2, &[80.]).overflow_hidden()),
    400.,
  );
  assert_eq!(tracks(&tree)[0], [10.]);
  let tree = laid_out(
    grid(style()).child(words(2, &[80.]).overflow_hidden().min_w(px(25.))),
    400.,
  );
  assert_eq!(tracks(&tree)[0], [25.]);
}

#[test]
fn items_stretch_unless_they_have_a_size_or_align() {
  let style = columns(vec![fixed(100.)], vec![fixed(50.)]);
  let aligned = |id: usize, align| {
    let mut item = node().id(id).w(px(20.)).h(px(10.));
    item.style().justify_self = align;
    item.style().align_self = align;
    item
  };
  let items = [
    cell(node().id(2usize), AUTO, AUTO),
    cell(aligned(3, None), AUTO, AUTO),
    cell(aligned(4, Some(AlignItems::Center)), AUTO, AUTO),
    cell(aligned(5, Some(AlignItems::FlexEnd)), AUTO, AUTO),
    cell(words(6, &[30.]), AUTO, AUTO).ml_auto().mr_auto(),
  ];
  let lines = |item: Node| cell(item, [line(1), GridLine::Auto], [line(1), GridLine::Auto]);
  let tree = laid_out(grid(style).children(items.map(lines)), 400.);
  assert_eq!(place(&tree, 2), [0., 0., 100., 50.]);
  assert_eq!(place(&tree, 3), [0., 0., 20., 10.]);
  assert_eq!(place(&tree, 4), [40., 20., 20., 10.]);
  assert_eq!(place(&tree, 5), [80., 40., 20., 10.]);
  // Auto margins center the box, which keeps its fit-content width.
  assert_eq!(place(&tree, 6), [35., 0., 30., 50.]);
}

#[test]
fn replaced_items_and_ratios_keep_their_size_at_the_start() {
  let style = columns(vec![fixed(100.)], vec![fixed(80.)]);
  let first = [line(1), GridLine::Auto];
  let mut image = cell(node().id(2usize), first, first).w(px(30.));
  grid_cell(&mut image).flags = GridItem::REPLACED;
  image.style().aspect_ratio = Some(2.);
  let mut ratio = cell(node().id(3usize), first, first);
  ratio.style().aspect_ratio = Some(2.);
  let tree = laid_out(grid(style).children([image, ratio]), 400.);
  assert_eq!(place(&tree, 2), [0., 0., 30., 15.]);
  // Like Chrome, a box with a ratio and an auto height keeps the height of its ratio.
  assert_eq!(place(&tree, 3), [0., 0., 100., 50.]);
}

#[test]
fn replaced_items_stretch_by_their_own_alignment() {
  // Like Chrome, `stretch` fills the area also for a replaced item, whatever its ratio.
  let style = columns(vec![fixed(100.)], vec![fixed(60.)]);
  let mut image = node().id(2usize);
  grid_cell(&mut image).flags = GridItem::REPLACED;
  image.style().aspect_ratio = Some(2.);
  image.style().justify_self = Some(crate::AlignItems::Stretch);
  image.style().align_self = Some(crate::AlignItems::Stretch);
  let tree = laid_out(grid(style).child(image), 400.);
  assert_eq!(place(&tree, 2), [0., 0., 100., 60.]);
}

#[test]
fn filled_items_stretch_but_not_below_their_min_content_width() {
  let style = columns(vec![fixed(20.), fixed(60.)], Vec::new());
  let fill = |id: usize| {
    let mut item = words(id, &[35.]);
    grid_cell(&mut item).flags = GridItem::FILL;
    item
  };
  let tree = laid_out(grid(style).children([fill(2), fill(3)]), 400.);
  assert_eq!(place(&tree, 2)[2], 35.);
  assert_eq!(place(&tree, 3)[2], 60.);
}

#[test]
fn percentages_of_items_resolve_against_their_area() {
  // Each item of one style resolves its percentages against its own area.
  let style = columns(vec![fixed(100.), fixed(300.)], Vec::new());
  let item = |id: usize| node().id(id).pt(Length::Fraction(0.1)).h(px(0.));
  let tree = laid_out(grid(style).children([item(2), item(3)]), 800.);
  assert_eq!(place(&tree, 2)[3], 10.);
  assert_eq!(place(&tree, 3)[3], 30.);
  assert_eq!(tracks(&tree)[1], [30.]);
  // A percent height counts as `auto` in the rows, and takes its share of the area in the end.
  let style = columns(vec![fixed(100.)], vec![fixed(60.)]);
  let half = node().id(2usize).h(Length::Fraction(0.5));
  let tree = laid_out(grid(style).child(half), 800.);
  assert_eq!(place(&tree, 2)[3], 30.);
}

#[test]
fn aspect_ratio_children_give_rows_their_height() {
  let style = columns(vec![fixed(300.), fixed(200.)], Vec::new());
  let mut ratio = node().id(3usize).w_full();
  ratio.style().aspect_ratio = Some(1.25);
  let items = [
    node().id(2usize).flex().flex_col().child(ratio),
    node().id(4usize),
  ];
  let tree = laid_out(grid(style).children(items), 800.);
  assert_eq!(tracks(&tree)[1], [240.]);
  // A scroll container keeps the height of its ratio, and a box whose ratio height is its least height grows to
  // its content.
  let style = columns(vec![fixed(300.), fixed(200.)], Vec::new());
  let mut clipped = node().id(2usize).overflow_hidden().child(node().h(px(90.)));
  clipped.style().aspect_ratio = Some(10.);
  let mut grown = node().id(3usize).child(node().h(px(90.)));
  grown.style().sizing = Some(Rc::new(crate::Sizing {
    width_limits: None,
    key: 1,
    width: None,
    height: Some(Box::new(|height| height)),
    ratio: Some(10.),
    definite: false,
  }));
  let tree = laid_out(grid(style).children([clipped, grown]), 800.);
  assert_eq!(tracks(&tree)[1], [90.]);
  assert_eq!(place(&tree, 2)[3], 30.);
}

#[test]
fn content_min_heights_count_as_zero_and_keep_the_content() {
  let style = columns(
    vec![fixed(100.)],
    vec![Track {
      min: TrackSize::Auto,
      max: TrackSize::Length(px(5.).into()),
    }],
  );
  let tall = |id: usize, flags| {
    let mut item = node().id(id).overflow_hidden().child(node().h(px(40.)));
    grid_cell(&mut item).flags = flags;
    item
  };
  let tree = laid_out(grid(style.clone()).child(tall(2, 0)), 400.);
  assert_eq!(tracks(&tree)[1], [5.]);
  assert_eq!(place(&tree, 2)[3], 5.);
  let tree = laid_out(
    grid(style).child(tall(2, GridItem::CONTENT_MIN_HEIGHT)),
    400.,
  );
  assert_eq!(tracks(&tree)[1], [5.]);
  assert_eq!(place(&tree, 2)[3], 40.);
}

#[test]
fn stretch_heights_and_area_heights_fill_the_row() {
  let style = columns(vec![fixed(100.)], vec![fixed(60.)]);
  let mut fill = node().id(2usize).h(px(10.));
  grid_cell(&mut fill).flags = GridItem::STRETCH_HEIGHT;
  let tree = laid_out(grid(style.clone()).child(fill), 400.);
  assert_eq!(place(&tree, 2)[3], 60.);
  // `calc-size(auto, size * 2)` takes the height of its area as `auto`.
  let mut sized = node().id(2usize);
  grid_cell(&mut sized).flags = GridItem::AREA_HEIGHT;
  sized.style().sizing = Some(Rc::new(crate::Sizing {
    width_limits: None,
    key: 7,
    width: None,
    height: Some(Box::new(|auto| auto / 2.)),
    ratio: None,
    definite: true,
  }));
  let tree = laid_out(grid(style).child(sized), 400.);
  assert_eq!(place(&tree, 2)[3], 30.);
}

#[test]
fn baselines_align_items_in_their_row() {
  let mut style = columns(vec![fixed(50.); 3], Vec::new());
  style.justify_items = None;
  let item = |id: usize, height: f32, align| {
    let mut item = node().id(id).h(px(height)).w(px(10.));
    item.style().align_self = align;
    item
  };
  let items = [
    item(2, 20., Some(AlignItems::Baseline)),
    item(3, 40., Some(AlignItems::Baseline)),
    item(4, 10., Some(AlignItems::LastBaseline)),
  ];
  let tree = laid_out(grid(style).children(items), 400.);
  // Boxes without text align their bottoms.
  assert_eq!(place(&tree, 2)[1], 20.);
  assert_eq!(place(&tree, 3)[1], 0.);
  assert_eq!(place(&tree, 4)[1], 30.);
  assert_eq!(tracks(&tree)[1], [40.]);
  let root = &tree.slots[tree.index(1usize.into()).unwrap() as usize];
  assert_eq!(root.baselines.first, Some(40.));
}

#[test]
fn the_first_row_gives_the_baseline_of_the_grid() {
  let style = columns(vec![fixed(50.); 2], vec![fixed(30.), fixed(30.)]);
  let mut text = node().id(3usize).h(px(10.));
  text.style().baseline = Baseline::Middle;
  text.style().align_self = Some(AlignItems::Baseline);
  let items = [
    cell(
      node().id(2usize).h(px(20.)),
      AUTO,
      [line(1), GridLine::Auto],
    ),
    cell(text, AUTO, [line(1), GridLine::Auto]),
  ];
  let tree = laid_out(grid(style).pt(px(4.)).children(items), 400.);
  let root = &tree.slots[tree.index(1usize.into()).unwrap() as usize];
  assert_eq!(root.baselines.first, Some(4. + 5.));
}

#[test]
fn content_distribution_moves_tracks_and_widens_gaps() {
  let mut style = columns(vec![fixed(20.); 3], vec![fixed(10.)]);
  style.axes[1].tracks = vec![fixed(10.)];
  let mut container = grid(style)
    .h(px(50.))
    .children((2usize..5).map(|id| node().id(id)));
  container.style().justify_content = Some(AlignContent::SpaceBetween);
  container.style().align_content = Some(AlignContent::End);
  let tree = laid_out(container, 200.);
  assert_eq!(place(&tree, 3)[..2], [90., 40.]);
  assert_eq!(place(&tree, 4)[..2], [180., 40.]);
  assert_eq!(tree.tracks(1usize).unwrap().gaps, [70., 0.]);
  assert_eq!(tree.tracks(1usize).unwrap().offsets, [0., 40.]);
  let mut centered = grid(columns(vec![fixed(20.)], Vec::new())).child(node().id(2usize));
  centered.style().justify_content = Some(AlignContent::Center);
  let tree = laid_out(centered, 200.);
  assert_eq!(place(&tree, 2)[0], 90.);
}

#[test]
fn rows_size_again_in_a_min_or_max_height() {
  let style = |rows| columns(vec![fixed(20.)], rows);
  let tree = laid_out(
    grid(style(vec![track(TrackSize::Auto); 2]))
      .min_h(px(100.))
      .children((2usize..4).map(|id| node().id(id).h(px(10.)))),
    400.,
  );
  assert_eq!(tracks(&tree)[1], [50., 50.]);
  // Flexible rows below `1fr` size again in the height they first gave the grid: here 40px, where the
  // `0.5fr` row takes half of the room that the `auto` row leaves.
  let flexible = |factor| Track {
    min: TrackSize::Length(px(0.).into()),
    max: TrackSize::Fr(factor),
  };
  let items = || [node().id(2usize).h(px(40.)), node().id(3usize).h(px(20.))];
  let rows = vec![flexible(0.5), track(TrackSize::Auto)];
  let tree = laid_out(grid(style(rows)).children(items()), 400.);
  assert_eq!(tracks(&tree)[1], [10., 30.]);
  assert_eq!(place(&tree, 1)[3], 40.);
  let rows = vec![flexible(1.); 2];
  let tree = laid_out(grid(style(rows)).max_h(px(30.)).children(items()), 400.);
  assert_eq!(tracks(&tree)[1], [15., 15.]);
}

#[test]
fn right_to_left_grids_mirror_their_columns() {
  let mut container = grid(columns(vec![fixed(30.), fixed(50.)], Vec::new()))
    .children((2usize..4).map(|id| node().id(id)));
  container.style().flow = Flow::RTL_BLOCK;
  let tree = laid_out(container, 200.);
  assert_eq!(place(&tree, 2)[..3], [170., 0., 30.]);
  assert_eq!(place(&tree, 3)[..3], [120., 0., 50.]);
}

#[test]
fn subgrids_take_the_tracks_and_gap_of_their_area() {
  let parent = columns(vec![fixed(50.), fixed(100.)], Vec::new());
  let mut sub = GridStyle::default();
  sub.axes[0].subgrid = true;
  let mut child = node().id(2usize).grid().pl(px(10.));
  child.style().grid = Some(Rc::new(sub));
  child.style().gap.width = Length::Auto;
  grid_cell(&mut child).lines[0] = [line(1), line(3)];
  let child = child.children([node().id(3usize).h(px(5.)), node().id(4usize).h(px(5.))]);
  let tree = laid_out(grid(parent).gap_x(px(6.)).child(child), 400.);
  assert_eq!(place(&tree, 2)[..3], [0., 0., 156.]);
  // The padding of the subgrid comes out of its first track.
  assert_eq!(place(&tree, 3)[..3], [10., 0., 40.]);
  assert_eq!(place(&tree, 4)[..3], [56., 0., 100.]);
}

#[test]
fn subgrids_size_the_parent_tracks_with_their_items() {
  let parent = columns(vec![track(TrackSize::Auto); 2], Vec::new());
  let mut sub = GridStyle::default();
  sub.axes[0].subgrid = true;
  let mut child = node().id(2usize).grid();
  child.style().grid = Some(Rc::new(sub));
  grid_cell(&mut child).lines[0] = [line(1), span(2)];
  let child = child.children([words(3, &[25.]), words(4, &[45.])]);
  let parent = grid(parent).child(child);
  let tree = laid_out(node().flex().child(parent), 400.);
  assert_eq!(tracks(&tree)[0], [25., 45.]);
  assert_eq!(place(&tree, 4)[..3], [25., 0., 45.]);
}

// A subgrid of columns with an id, the lines of its area and its items.
fn subgrid(id: usize, lines: [GridLine; 2], items: Vec<Node>) -> Node {
  let mut sub = GridStyle::default();
  sub.axes[0].subgrid = true;
  let mut child = node().id(id).grid();
  child.style().grid = Some(Rc::new(sub));
  child.style().gap.width = Length::Auto;
  grid_cell(&mut child).lines[0] = lines;
  child.children(items)
}

#[test]
fn subgrids_with_their_own_gap_move_half_the_difference_into_their_items_like_chrome() {
  let parent = columns(vec![fixed(100.), fixed(100.), fixed(100.)], Vec::new());
  let mut child = subgrid(
    2,
    [line(1), line(4)],
    (3usize..6).map(|id| node().id(id)).collect(),
  );
  child.style().gap.width = px(30.).into();
  let tree = laid_out(grid(parent).gap_x(px(10.)).child(child), 400.);
  // The lines stay in the middle of the gaps of the parent.
  assert_eq!(place(&tree, 3)[..3], [0., 0., 90.]);
  assert_eq!(place(&tree, 4)[..3], [120., 0., 80.]);
  assert_eq!(place(&tree, 5)[..3], [230., 0., 90.]);
  // Items size the tracks of the parent with that half too.
  let parent = columns(vec![track(TrackSize::Auto); 2], Vec::new());
  let mut child = subgrid(
    2,
    [line(1), line(3)],
    vec![words(3, &[25.]), words(4, &[45.])],
  );
  child.style().gap.width = px(30.).into();
  let parent = grid(parent).gap_x(px(10.)).child(child);
  let tree = laid_out(node().flex().child(parent), 400.);
  assert_eq!(tracks(&tree)[0], [35., 55.]);
}

#[test]
fn subgrid_items_size_the_parent_tracks_with_the_edges_of_each_subgrid_like_chrome() {
  let parent = columns(vec![track(TrackSize::Auto); 3], Vec::new());
  let inner = subgrid(
    3,
    [line(2), line(4)],
    vec![words(4, &[10.]), words(5, &[20.])],
  )
  .pr(px(3.));
  let outer = subgrid(2, [line(1), line(4)], vec![words(6, &[15.]), inner])
    .pl(px(5.))
    .pr(px(7.));
  let tree = laid_out(node().flex().child(grid(parent).child(outer)), 400.);
  assert_eq!(tracks(&tree)[0], [20., 10., 30.]);
  assert_eq!(place(&tree, 5)[..3], [10., 0., 20.]);
}

#[test]
fn subgrids_fill_their_area_whatever_their_max_width_says() {
  let parent = columns(vec![fixed(100.); 3], Vec::new());
  let child = subgrid(2, [line(1), line(4)], vec![node().id(3usize)]).max_w(px(120.));
  let tree = laid_out(grid(parent).child(child), 400.);
  assert_eq!(place(&tree, 2)[..3], [0., 0., 300.]);
}

#[test]
fn subgrids_take_the_names_of_the_parent_and_their_own_lists() {
  let mut parent = columns(vec![fixed(50.), fixed(60.), fixed(70.)], Vec::new());
  parent.axes[0].names = vec![(7, 2)];
  let mut child = subgrid(
    2,
    [line(2), line(4)],
    vec![
      cell(
        node().id(3usize),
        [
          GridLine::Name {
            name: 7,
            area: 0,
            nth: 0,
          },
          GridLine::Auto,
        ],
        AUTO,
      ),
      cell(
        node().id(4usize),
        [
          GridLine::Name {
            name: 8,
            area: 0,
            nth: 0,
          },
          GridLine::Auto,
        ],
        AUTO,
      ),
      cell(
        node().id(5usize),
        [
          GridLine::Name {
            name: 9,
            area: 0,
            nth: 0,
          },
          GridLine::Auto,
        ],
        AUTO,
      ),
    ],
  );
  let mut own = (**child.style().grid.as_ref().unwrap()).clone();
  // `subgrid [x] []`, where name 0 marks a list.
  own.axes[0].names = vec![(0, 0), (8, 0), (0, 1)];
  child.style().grid = Some(Rc::new(own));
  let tree = laid_out(grid(parent).child(child), 400.);
  assert_eq!(place(&tree, 3)[..3], [60., 0., 70.]);
  assert_eq!(place(&tree, 4)[..3], [0., 0., 60.]);
  // A name that no line has goes after the subgrid, and so in its last track.
  assert_eq!(place(&tree, 5)[..3], [60., 0., 70.]);
}

#[test]
fn fixed_tables_size_columns_from_their_first_row_and_cols() {
  let mut style = columns(Vec::new(), Vec::new());
  style.table = Some(Box::new(GridTable {
    columns: vec![px(40.).into(), Length::Auto, Length::Auto],
    fixed: true,
    ..GridTable::default()
  }));
  let auto = crate::CellWidth::Auto;
  let items = [
    row_cell(node().id(2usize), 10, auto),
    row_cell(node().id(3usize), 10, px_width(60.)),
    row_cell(node().id(4usize), 10, auto),
    row_cell(node().id(6usize), 11, auto),
    row_cell(node().id(5usize), 11, px_width(150.)),
  ];
  let tree = laid_out(grid(style).w(px(200.)).children(items), 400.);
  // The first row sets the widths, and the rest goes to the columns without one.
  assert_eq!(tracks(&tree)[0], [40., 60., 100.]);
  assert_eq!(place(&tree, 5)[..3], [40., 0., 60.]);
}

#[test]
fn percent_cells_grow_their_columns_to_their_share() {
  let mut style = columns(Vec::new(), Vec::new());
  style.table = Some(Box::default());
  let half = crate::CellWidth::Share(0.5f32.to_bits());
  let items = [
    row_cell(words(2, &[20.]), 10, half),
    row_cell(words(3, &[30.]), 10, crate::CellWidth::Auto),
  ];
  let tree = laid_out(node().flex().child(grid(style).children(items)), 400.);
  // A 50% column makes room for its share beside 30px.
  assert_eq!(tracks(&tree)[0], [30., 30.]);
}

#[test]
fn captions_sit_outside_the_border_box_of_their_table() {
  let mut style = columns(vec![fixed(50.); 2], Vec::new());
  style.table = Some(Box::default());
  let auto = crate::CellWidth::Auto;
  let mut caption = row_cell(node().id(2usize).h(px(20.)), 2, auto);
  grid_cell(&mut caption).flags = GridItem::CAPTION;
  let mut below = row_cell(node().id(5usize).h(px(8.)), 5, auto);
  grid_cell(&mut below).flags = GridItem::CAPTION | GridItem::BOTTOM;
  let at = |id: usize| row_cell(node().id(id).h(px(10.)), 10, auto);
  let table = grid(style)
    .gap_x(px(4.))
    .gap_y(px(4.))
    .pl(px(3.))
    .pr(px(3.))
    .pt(px(2.))
    .pb(px(2.))
    .border(px(1.))
    .children([caption, at(3), at(4), below]);
  let tree = laid_out(node().flex().child(table), 400.);
  // The caption spans the border box, above the border and padding of the table.
  assert_eq!(place(&tree, 2), [0., 0., 4. + 104. + 4., 20.]);
  assert_eq!(place(&tree, 3)[..2], [4., 3. + 16. + 4.]);
  let bottom = 3. + 16. + 4. + 10. + 4. - 4. + 3.;
  assert_eq!(place(&tree, 5)[..2], [0., bottom]);
  assert_eq!(tree.tracks(1usize).unwrap().captions, [20., 8.]);
  assert_eq!(place(&tree, 1)[3], bottom + 8.);
}

#[test]
fn table_rows_take_the_height_of_their_row() {
  let mut style = columns(vec![fixed(50.)], Vec::new());
  style.table = Some(Box::new(GridTable {
    rows: vec![([11, 1], px(25.))],
    ..GridTable::default()
  }));
  let at = |id: usize, row: u32| row_cell(node().id(id).h(px(10.)), row, crate::CellWidth::Auto);
  let tree = laid_out(grid(style).children([at(2, 10), at(3, 11)]), 400.);
  assert_eq!(tracks(&tree)[1], [10., 25.]);
  // Cells stretch to their row.
  assert_eq!(place(&tree, 3)[3], 25.);
}

#[test]
fn table_rows_past_4096_have_their_own_tracks() {
  let mut style = columns(Vec::new(), Vec::new());
  style.table = Some(Box::new(GridTable {
    rows: (0..5000).map(|row| ([row, 1], px(10.))).collect(),
    ..GridTable::default()
  }));
  let tree = laid_out(grid(style).child(spanned(2, 4999, 1, [1, 1])), 400.);
  assert_eq!(tracks(&tree)[1].len(), 5000);
  assert_eq!(place(&tree, 2)[1], 49990.);
}

#[test]
fn table_rows_without_cells_are_rows_of_the_grid() {
  let mut style = columns(vec![fixed(50.); 2], Vec::new());
  style.table = Some(Box::new(GridTable {
    rows: vec![
      ([10, 1], px(0.)),
      ([11, 1], px(25.)),
      ([12, 1], px(0.)),
      ([13, 1], px(5.)),
    ],
    ..GridTable::default()
  }));
  let items = [
    spanned(2, 10, 1, [1, 3]),
    spanned(3, 10, 1, [1, 1]),
    spanned(4, 12, 1, [1, 1]),
  ];
  let tree = laid_out(grid(style).children(items), 400.);
  // The span takes the empty row, and the empty rows after the last cell are rows too.
  assert_eq!(tracks(&tree)[1], [10., 25., 10., 5.]);
  assert_eq!(place(&tree, 2)[3], 45.);
  let rows = &tree.tracks(1usize).unwrap().rows;
  assert_eq!(rows[1], [0., 10., 100., 25.]);
  assert_eq!(rows[3], [0., 45., 100., 5.]);
}

#[test]
fn grid_lines_make_the_containing_block_of_absolute_boxes() {
  let style = columns(vec![fixed(30.), fixed(50.)], vec![fixed(20.); 2]);
  let mut container = grid(style).pl(px(5.)).pt(px(5.)).w(px(100.)).h(px(60.));
  container.style().contains = Escape::ABSOLUTE;
  let absolute = |id: usize| {
    let mut item = node().id(id).absolute().w(px(10.)).h(px(10.));
    item.style().escape = Escape::ABSOLUTE;
    item
  };
  let mut centered = cell(absolute(3), [line(2), line(3)], [line(2), line(3)]);
  centered.style().justify_self = Some(AlignItems::Center);
  let items = [
    cell(absolute(2), [line(2), GridLine::Auto], AUTO)
      .left(px(1.))
      .top(px(2.)),
    centered,
    absolute(4).right(px(0.)).bottom(px(0.)),
    node().id(5usize),
  ];
  let tree = laid_out(container.children(items), 400.);
  assert_eq!(place(&tree, 2)[..2], [5. + 30. + 1., 2.]);
  assert_eq!(place(&tree, 3)[..2], [5. + 30. + 20., 5. + 20.]);
  // `auto` lines are the padding edges.
  assert_eq!(place(&tree, 4)[..2], [90., 50.]);
  assert_eq!(place(&tree, 5)[..2], [5., 5.]);
}

#[test]
fn hidden_children_take_no_cell() {
  let style = columns(vec![fixed(30.); 2], Vec::new());
  let items = [
    node().id(2usize),
    node().id(3usize).hidden(),
    node().id(4usize),
  ];
  let tree = laid_out(grid(style).children(items), 400.);
  assert_eq!(place(&tree, 4)[0], 30.);
  assert_eq!(place(&tree, 3), [0.; 4]);
}

#[test]
fn relative_items_move_from_their_place() {
  let style = columns(vec![fixed(30.)], vec![fixed(20.)]);
  let item = node().id(2usize).left(px(4.)).top(Length::Fraction(0.5));
  let tree = laid_out(grid(style).child(item), 400.);
  assert_eq!(place(&tree, 2), [4., 10., 30., 20.]);
}

#[test]
fn changed_cells_and_contents_lay_out_again() {
  let style = || columns(vec![track(TrackSize::Auto); 2], Vec::new());
  let page = |first: [GridLine; 2], width: f32| {
    let items = [cell(words(2, &[width]), first, AUTO), words(3, &[10.])];
    node().flex().child(grid(style()).children(items))
  };
  let mut tree = Tree::default();
  lay_out(&mut tree, page(AUTO, 20.), 400.);
  assert_eq!(tracks(&tree)[0], [20., 10.]);
  lay_out(&mut tree, page([line(2), GridLine::Auto], 20.), 400.);
  assert_eq!(place(&tree, 2)[0], 10.);
  assert_eq!(place(&tree, 3)[0], 0.);
  lay_out(&mut tree, page([line(2), GridLine::Auto], 35.), 400.);
  assert_eq!(tracks(&tree)[0], [10., 35.]);
}

mod review {
  use super::*;

  #[test]
  fn r_empty_grid_keeps_its_rows() {
    let style = columns(vec![fixed(50.)], vec![fixed(100.)]);
    let tree = laid_out(node().id(9usize).flex().flex_col().child(grid(style)), 400.);
    assert_eq!(place(&tree, 1)[3], 100.);
  }

  #[test]
  fn r_one_item_grid_keeps_its_rows() {
    let style = columns(vec![fixed(50.)], vec![fixed(100.)]);
    let g = grid(style).child(node().id(2usize).h(px(1.)));
    let tree = laid_out(node().id(9usize).flex().flex_col().child(g), 400.);
    assert_eq!(place(&tree, 1)[3], 100.);
  }

  #[test]
  fn r_ratio_item_with_a_height_takes_its_ratio_width() {
    let style = columns(vec![fixed(300.)], Vec::new());
    let mut item = node().id(2usize).h(px(100.));
    item.style().aspect_ratio = Some(2.);
    let tree = laid_out(grid(style).child(item), 800.);
    assert_eq!(place(&tree, 2)[2], 200.);
  }

  #[test]
  fn r_absolute_end_line_past_the_grid_is_auto() {
    let style = columns(vec![fixed(30.); 3], vec![fixed(20.)]);
    let mut container = grid(style).pl(px(5.)).w(px(200.)).h(px(60.));
    container.style().gap.width = px(10.).into();
    container.style().contains = Escape::ABSOLUTE;
    let mut item = cell(node().id(2usize).absolute(), [line(1), line(10)], AUTO)
      .h(px(10.))
      .left(px(0.))
      .right(px(0.));
    item.style().escape = Escape::ABSOLUTE;
    let tree = laid_out(container.child(item), 400.);
    let p = place(&tree, 2);
    assert_eq!([p[0], p[2]], [5., 195.]);
  }

  #[test]
  fn r_absolute_lines_in_collapsed_auto_fit_tracks() {
    let mut style = columns(Vec::new(), vec![fixed(20.)]);
    style.axes[0].repeat = Some(Box::new(crate::AutoRepeat {
      at: 0,
      tracks: vec![fixed(50.)],
      names: Vec::new(),
      before: 0,
      fit: true,
    }));
    let mut container = grid(style).w(px(300.)).h(px(60.));
    container.style().contains = Escape::ABSOLUTE;
    let mut item = cell(node().id(3usize).absolute(), [line(2), line(3)], AUTO)
      .h(px(10.))
      .left(px(0.))
      .right(px(0.));
    item.style().escape = Escape::ABSOLUTE;
    let tree = laid_out(
      container.children([node().id(2usize).h(px(5.)), item]),
      400.,
    );
    let p = place(&tree, 3);
    assert_eq!([p[0], p[2]], [50., 0.]);
  }

  #[test]
  fn r_rtl_grid_wider_than_its_tracks_by_min_width() {
    let style = columns(vec![fixed(50.)], Vec::new());
    let mut g = grid(style)
      .min_w(px(300.))
      .child(node().id(2usize).h(px(5.)));
    g.style().flow |= Flow::RTL_BLOCK;
    let tree = laid_out(node().id(9usize).flex().child(g), 400.);
    assert_eq!(place(&tree, 1)[2], 300.);
    assert_eq!(place(&tree, 2)[0], 250.);
  }

  #[test]
  fn r_last_baseline_is_from_the_last_row_not_the_last_child() {
    let style = columns(vec![fixed(50.)], vec![fixed(30.), fixed(30.)]);
    let first = cell(
      node().id(2usize).h(px(10.)),
      AUTO,
      [line(2), GridLine::Auto],
    );
    let second = cell(
      node().id(3usize).h(px(10.)),
      AUTO,
      [line(1), GridLine::Auto],
    );
    let tree = laid_out(grid(style).children([first, second]), 400.);
    let root = &tree.slots[tree.index(1usize.into()).unwrap() as usize];
    // The item in the last row (row 2) is the first child: its bottom is 40.
    assert_eq!(root.baselines.last, Some(40.));
  }
}

#[test]
fn subgrids_of_rows_take_the_rows_of_their_area() {
  let parent = columns(vec![fixed(100.)], vec![fixed(20.), track(TrackSize::Auto)]);
  let mut sub = GridStyle {
    column_flow: true,
    ..GridStyle::default()
  };
  sub.axes[1].subgrid = true;
  let mut child = cell(node().id(2usize).grid(), AUTO, [line(1), line(3)]);
  child.style().grid = Some(Rc::new(sub));
  child.style().gap.height = Length::Auto;
  let child = child.children([node().id(3usize).h(px(5.)), node().id(4usize).h(px(30.))]);
  let tree = laid_out(grid(parent).gap_y(px(4.)).child(child), 400.);
  // The items of the subgrid size the rows of the parent, and take the gap of the parent.
  assert_eq!(tracks(&tree)[1], [20., 30.]);
  assert_eq!(place(&tree, 2)[3], 54.);
  assert_eq!(place(&tree, 4)[1], 24.);
}

#[test]
fn absolute_boxes_take_named_and_right_to_left_lines() {
  let mut style = columns(vec![fixed(30.), fixed(50.)], vec![fixed(20.)]);
  style.axes[0].names = vec![(7, 1)];
  let page = |rtl: bool, lines: [GridLine; 2]| {
    let mut container = grid(style.clone()).w(px(100.)).h(px(40.));
    container.style().contains = Escape::ABSOLUTE;
    if rtl {
      container.style().flow = Flow::RTL_BLOCK;
    }
    let mut item = cell(node().id(2usize).absolute(), lines, AUTO)
      .h(px(10.))
      .left(px(0.))
      .right(px(0.));
    item.style().escape = Escape::ABSOLUTE;
    laid_out(container.child(item), 400.)
  };
  let named = GridLine::Name {
    name: 7,
    area: 0,
    nth: 0,
  };
  let tree = page(false, [named, GridLine::Auto]);
  assert_eq!([place(&tree, 2)[0], place(&tree, 2)[2]], [30., 70.]);
  // The first column of a right-to-left grid is at its right.
  let tree = page(true, [line(1), line(2)]);
  assert_eq!([place(&tree, 2)[0], place(&tree, 2)[2]], [70., 30.]);
  let tree = page(true, [named, GridLine::Auto]);
  assert_eq!([place(&tree, 2)[0], place(&tree, 2)[2]], [0., 70.]);
}

#[test]
fn safe_alignment_applies_to_its_own_axis() {
  let mut style = columns(vec![fixed(150.)], vec![fixed(10.)]);
  style.safe = [true, false];
  let mut container = grid(style).w(px(100.)).h(px(50.)).child(node().id(2usize));
  container.style().justify_content = Some(AlignContent::Center);
  container.style().align_content = Some(AlignContent::Center);
  let tree = laid_out(container, 400.);
  assert_eq!(place(&tree, 2)[..2], [0., 20.]);
  // Without `safe`, overflowing tracks are centered too.
  let mut style = columns(vec![fixed(150.)], vec![fixed(10.)]);
  style.safe = [false, false];
  let mut container = grid(style).w(px(100.)).h(px(50.)).child(node().id(2usize));
  container.style().justify_content = Some(AlignContent::Center);
  let tree = laid_out(container, 400.);
  assert_eq!(place(&tree, 2)[0], -25.);
}

#[test]
fn empty_tables_keep_their_rows() {
  let mut style = columns(vec![fixed(50.)], vec![fixed(30.)]);
  style.table = Some(Box::default());
  let tree = laid_out(node().flex().flex_col().child(grid(style)), 400.);
  assert_eq!(place(&tree, 1)[2..], [400., 30.]);
}

mod review2 {
  use super::*;

  fn absolute(item: Node) -> Node {
    let mut item = item.absolute().h(px(10.)).left(px(0.)).right(px(0.));
    item.style().escape = Escape::ABSOLUTE;
    item
  }

  fn holder(style: GridStyle, gap: f32) -> Node {
    let mut container = grid(style).pl(px(5.)).w(px(200.)).h(px(60.));
    container.style().gap.width = px(gap).into();
    container.style().contains = Escape::ABSOLUTE;
    container
  }

  #[test]
  fn q_grid_with_only_an_absolute_child_keeps_its_rows() {
    let style = columns(vec![fixed(50.)], vec![fixed(100.)]);
    let g = grid(style).child(node().id(2usize).absolute().w(px(5.)).h(px(5.)));
    let tree = laid_out(node().id(9usize).flex().flex_col().child(g), 400.);
    assert_eq!(place(&tree, 1)[3], 100.);
  }

  #[test]
  fn q_absolute_start_at_the_last_line() {
    // Columns end at 5 + 90 + 20 = 115. Line 4 is there; the box runs to the padding edge 200.
    let item = absolute(cell(node().id(2usize), [line(4), GridLine::Auto], AUTO));
    let tree = laid_out(
      holder(columns(vec![fixed(30.); 3], vec![fixed(20.)]), 10.).child(item),
      400.,
    );
    let p = place(&tree, 2);
    assert_eq!([p[0], p[2]], [115., 85.]);
  }

  #[test]
  fn q_absolute_negative_start_before_the_grid_is_auto() {
    let item = absolute(cell(node().id(2usize), [line(-10), line(-1)], AUTO));
    let tree = laid_out(
      holder(columns(vec![fixed(30.); 3], vec![fixed(20.)]), 0.).child(item),
      400.,
    );
    let p = place(&tree, 2);
    assert_eq!([p[0], p[2]], [0., 95.]);
  }

  #[test]
  fn q_auto_fit_two_collapsed_runs() {
    let mut style = columns(Vec::new(), vec![fixed(20.)]);
    style.axes[0].repeat = Some(Box::new(crate::AutoRepeat {
      at: 0,
      tracks: vec![fixed(50.)],
      names: Vec::new(),
      before: 0,
      fit: true,
    }));
    let mut container = grid(style).w(px(300.)).h(px(60.));
    container.style().contains = Escape::ABSOLUTE;
    let items = [
      cell(node().id(2usize).h(px(5.)), [line(1), GridLine::Auto], AUTO),
      cell(node().id(3usize).h(px(5.)), [line(4), GridLine::Auto], AUTO),
      absolute(cell(node().id(4usize), [line(2), line(4)], AUTO)),
      absolute(cell(node().id(5usize), [line(4), line(6)], AUTO)),
    ];
    let tree = laid_out(container.children(items), 400.);
    assert_eq!(place(&tree, 3)[0], 50.);
    let a = place(&tree, 4);
    assert_eq!([a[0], a[2]], [50., 0.]);
    let b = place(&tree, 5);
    assert_eq!([b[0], b[2]], [50., 50.]);
  }

  #[test]
  fn q_ratio_item_with_a_max_height() {
    let style = columns(vec![fixed(300.)], Vec::new());
    let mut item = node().id(2usize).max_h(px(100.));
    item.style().aspect_ratio = Some(2.);
    let tree = laid_out(grid(style).child(item), 800.);
    assert_eq!(place(&tree, 2)[2..], [200., 100.]);
  }

  #[test]
  fn q_last_baseline_with_a_spanning_item() {
    let style = columns(vec![fixed(50.); 2], vec![fixed(30.), fixed(30.)]);
    let mid = |id: usize, h: f32| {
      let mut item = node().id(id).h(px(h));
      item.style().baseline = Baseline::Middle;
      item
    };
    let tall = cell(mid(2, 60.), [line(1), GridLine::Auto], [line(1), span(2)]);
    let low = cell(
      mid(3, 10.),
      [line(2), GridLine::Auto],
      [line(2), GridLine::Auto],
    );
    let tree = laid_out(grid(style).children([tall, low]), 400.);
    let root = &tree.slots[tree.index(1usize.into()).unwrap() as usize];
    assert_eq!(root.baselines.last, Some(35.));
  }
}

// Chrome's numbers, from Chromium 1254 (headless): a flex column doesn't take a max-height through the ratio.
#[test]
fn ratio_max_height_in_a_flex_column() {
  let mut item = node().id(2usize).max_h(px(100.));
  item.style().aspect_ratio = Some(2.);
  let tree = laid_out(
    node().id(1usize).flex().flex_col().w(px(300.)).child(item),
    800.,
  );
  assert_eq!(place(&tree, 2)[2..], [300., 100.]);
}

#[test]
fn min_and_max_sizes_limit_ratio_items_like_chrome() {
  let page = |set: &dyn Fn(Node) -> Node| {
    let mut item = set(node().id(2usize));
    item.style().aspect_ratio = Some(2.);
    let tree = laid_out(
      grid(columns(vec![fixed(300.)], Vec::new())).child(item),
      800.,
    );
    place(&tree, 2)[2..].to_vec()
  };
  assert_eq!(page(&|item| item.min_h(px(200.))), [400., 200.]);
  assert_eq!(page(&|item| item.max_w(px(100.))), [100., 50.]);
  assert_eq!(page(&|item| item.min_w(px(400.))), [400., 200.]);
  assert_eq!(page(&|item| item), [300., 150.]);
}

#[test]
fn absolute_lines_resolve_alone_and_swap() {
  let style = columns(vec![fixed(30.); 3], vec![fixed(20.)]);
  let place_of = |lines: [GridLine; 2]| {
    let mut container = grid(style.clone()).pl(px(5.)).w(px(200.)).h(px(60.));
    container.style().contains = Escape::ABSOLUTE;
    let mut item = cell(node().id(2usize).absolute(), lines, AUTO)
      .h(px(10.))
      .left(px(0.))
      .right(px(0.));
    item.style().escape = Escape::ABSOLUTE;
    let tree = laid_out(container.child(item), 400.);
    [place(&tree, 2)[0], place(&tree, 2)[2]]
  };
  // As in Chrome: `4 / auto` starts at the last line, `3 / 1` is `1 / 3`, and `2 / -10` ends at the padding edge.
  assert_eq!(place_of([line(4), GridLine::Auto]), [95., 105.]);
  assert_eq!(place_of([line(3), line(1)]), [5., 60.]);
  assert_eq!(place_of([line(2), line(-10)]), [35., 165.]);
  assert_eq!(place_of([line(2), line(2)]), [35., 165.]);
}

#[test]
fn a_small_grid_after_a_large_one_gives_its_vectors_back() {
  let page = |count: usize| {
    let items = (2..2 + count).map(|id| node().id(id).h(px(1.)));
    grid(columns(vec![fixed(10.)], Vec::new())).children(items)
  };
  let mut tree = Tree::default();
  lay_out(&mut tree, page(3000), 400.);
  assert!(
    tree
      .grids
      .iter()
      .any(|scratch| scratch.items.capacity() >= 3000)
  );
  lay_out(&mut tree, page(2), 400.);
  assert!(
    tree
      .grids
      .iter()
      .all(|scratch| scratch.items.capacity() < 3000)
  );
}

#[test]
fn calc_widths_of_leaf_items_resolve_against_their_area() {
  let style = columns(vec![fixed(100.), fixed(100.)], vec![fixed(60.)]);
  let items = [
    node().id(2usize),
    node().id(3usize).w(Length::Calc(0.5, px(20.))),
  ];
  let tree = laid_out(grid(style.clone()).children(items), 800.);
  assert_eq!(place(&tree, 3), [100., 0., 70., 60.]);
  let items = [
    node().id(2usize),
    node().id(3usize).w(Length::Fraction(0.7)),
  ];
  let tree = laid_out(grid(style).children(items), 800.);
  assert_eq!(place(&tree, 3), [100., 0., 70., 60.]);
}

#[test]
fn sizing_passes_leave_no_layout_behind_a_cached_box() {
  // A sizing pass, like the baselines of a flex row in a grid contribution, lays out a box at another width. A
  // later cached layout of the box around it must not keep the places of that pass.
  let page = || {
    node()
      .id(3usize)
      .flex()
      .flex_col()
      .child(node().id(4usize).child(words(5, &[40., 50., 60.])))
  };
  let mut tree = Tree::default();
  lay_out(&mut tree, page(), 400.);
  let index = tree.index(4usize.into()).unwrap() as usize;
  let mut layout = LayoutTree {
    slots: &mut tree.slots,
    window: None,
    grids: &mut tree.grids,
    scale: 1.,
    exact: false,
    floats: Vec::new(),
    shaped_floats: false,
    ceiling: f32::NEG_INFINITY,
    reach: f32::NEG_INFINITY,
    prune_below: f32::INFINITY,
    origin: [0.; 2],
    natural: false,
    naturals: Vec::new(),
    contributing: false,
    guesses: 0,
    active: false,
    joined: false,
    hung: Vec::new(),
    baseline_items: Default::default(),
    rows: Default::default(),
    viewport: [400., 600.],
    roomed: Vec::new(),
  };
  let narrow = taffy::Size {
    width: Some(50.),
    height: None,
  };
  let space = taffy::Size {
    width: taffy::AvailableSpace::Definite(50.),
    height: taffy::AvailableSpace::MaxContent,
  };
  layout.compute_child_layout(
    NodeId::from(index),
    super::grid::input(
      narrow,
      narrow,
      space,
      RunMode::PerformLayout,
      taffy::RequestedAxis::Both,
    ),
  );
  lay_out(&mut tree, page(), 400.);
}

#[test]
fn boxes_laid_out_beside_floats_clear_their_layout_mark() {
  // A box beside floats is laid out without the cache. Its layout must still clear its mark, or a later sizing
  // pass inside it can't mark the boxes around it.
  let mut tree = Tree::default();
  lay_out(
    &mut tree,
    node().id(3usize).flex().flex_col().child(
      node()
        .id(4usize)
        .child(node().id(6usize).child(words(5, &[40.]))),
    ),
    400.,
  );
  let index = tree.index(4usize.into()).unwrap() as usize;
  // A layout of a box in it marked it.
  tree.slots[index].unlaid = true;
  let mut layout = LayoutTree {
    slots: &mut tree.slots,
    window: None,
    grids: &mut tree.grids,
    scale: 1.,
    exact: false,
    floats: Vec::new(),
    shaped_floats: false,
    ceiling: f32::NEG_INFINITY,
    reach: f32::NEG_INFINITY,
    prune_below: f32::INFINITY,
    origin: [0.; 2],
    natural: false,
    naturals: Vec::new(),
    contributing: false,
    guesses: 0,
    active: true,
    joined: false,
    hung: Vec::new(),
    baseline_items: Default::default(),
    rows: Default::default(),
    viewport: [400., 600.],
    roomed: Vec::new(),
  };
  let size = taffy::Size {
    width: Some(400.),
    height: None,
  };
  layout.compute_child_layout(
    NodeId::from(index),
    super::grid::input(
      size,
      size,
      taffy::Size {
        width: taffy::AvailableSpace::Definite(400.),
        height: taffy::AvailableSpace::MaxContent,
      },
      RunMode::PerformLayout,
      taffy::RequestedAxis::Both,
    ),
  );
  assert!(tree.slots[index].uncached && !tree.slots[index].unlaid);
}

#[test]
fn wrapping_flex_items_give_their_widest_min_content() {
  // Like Chrome, a wrapping flex box is as narrow as its widest item, whatever the flex bases and gaps.
  let item = |id: usize, widths: &[f32]| {
    let mut item = words(id, widths);
    item.style().flex_basis = px(100.).into();
    item.style().flex_grow = 1.;
    item
  };
  let mut wrap = node().id(2usize).flex().flex_row().flex_wrap();
  wrap.style().gap.width = px(20.).into();
  let wrap = wrap.children([item(3, &[30.]), item(4, &[45., 10.])]);
  let style = columns(vec![track(TrackSize::MinContent)], Vec::new());
  let tree = laid_out(grid(style).child(wrap), 400.);
  assert_eq!(tracks(&tree)[0], [45.]);
}

#[test]
fn ratio_items_take_their_width_from_a_definite_height_like_chrome() {
  // Columns of 100px and a row of 50px: `start` in the columns or `stretch` in the rows gives a 50x50 box.
  let style = columns(vec![fixed(100.), fixed(100.)], vec![fixed(50.)]);
  let mut start = node().id(2usize).child(words(4, &[65.]));
  start.style().aspect_ratio = Some(1.);
  start.style().justify_self = Some(crate::AlignItems::FlexStart);
  let mut stretch = node().id(3usize);
  stretch.style().aspect_ratio = Some(1.);
  stretch.style().align_self = Some(crate::AlignItems::Stretch);
  let tree = laid_out(grid(style).children([start, stretch]), 400.);
  assert_eq!(place(&tree, 2), [0., 0., 50., 50.]);
  assert_eq!(place(&tree, 3), [100., 0., 50., 50.]);
}

#[test]
fn repetitions_fill_the_min_or_max_height_like_chrome() {
  // Rows of 30px repeat until they reach a min-height of 100px, and stay within a max-height of 100px.
  let repeat = |mut grid: Node| {
    let mut style = columns(Vec::new(), Vec::new());
    style.axes[1].repeat = Some(Box::new(crate::AutoRepeat {
      at: 0,
      tracks: vec![fixed(30.)],
      names: Vec::new(),
      before: 0,
      fit: false,
    }));
    grid.style().grid = Some(Rc::new(style));
    grid
  };
  let tree = laid_out(repeat(node().id(1usize).grid().min_h(px(100.))), 400.);
  assert_eq!(tracks(&tree)[1], [30.; 4]);
  let tree = laid_out(repeat(node().id(1usize).grid().max_h(px(100.))), 400.);
  assert_eq!(tracks(&tree)[1], [30.; 3]);
}

#[test]
fn shrunk_items_keep_their_percent_margins_like_chrome() {
  // A column of 100px: `start` items shrink to their content, and percent margins are of the area.
  let style = columns(vec![fixed(100.)], Vec::new());
  let item = |id: usize, margin: crate::Edges<Length>| {
    let mut item = words(id, &[20.]);
    item.style().justify_self = Some(crate::AlignItems::FlexStart);
    item.style().margin = margin;
    item
  };
  let right = crate::Edges {
    right: Length::Fraction(0.1),
    ..crate::Edges::all(px(0.).into())
  };
  let left = crate::Edges {
    left: Length::Fraction(0.5),
    ..crate::Edges::all(px(0.).into())
  };
  let tree = laid_out(grid(style).children([item(2, right), item(3, left)]), 400.);
  assert_eq!(place(&tree, 2)[2], 20.);
  assert_eq!(place(&tree, 3)[..3], [50., 10., 20.]);
}

#[test]
fn shrunk_items_keep_their_content_beside_percent_padding_like_chrome() {
  // A column of 100px: a `start` item shrinks to its content plus a padding of 10% of the area.
  let style = columns(vec![fixed(100.)], Vec::new());
  let mut item = words(2, &[20.]);
  item.style().justify_self = Some(crate::AlignItems::FlexStart);
  item.style().padding = crate::Edges {
    left: Length::Fraction(0.1),
    ..crate::Edges::all(px(0.).into())
  };
  let tree = laid_out(grid(style).child(item), 400.);
  assert_eq!(place(&tree, 2)[2], 30.);
}

#[test]
fn items_with_floats_keep_their_own_width_like_chrome() {
  // A column of 270px: an item of 200px with a float and a wide block in it stays 200px wide.
  let style = columns(vec![fixed(270.)], Vec::new());
  let mut float = node().id(3usize).w(px(30.)).h(px(30.));
  float.style().flow = crate::Flow::FLOAT;
  let item = node()
    .id(2usize)
    .flex()
    .flex_col()
    .w(px(200.))
    .children([float, node().id(4usize).w(px(250.)).h(px(10.))]);
  let tree = laid_out(grid(style).child(item), 400.);
  assert_eq!(place(&tree, 2)[2], 200.);
}

// A cell of a table in row `row` of row group `group`, with spans.
fn spanned(id: usize, row: u32, group: u32, spans: [u16; 2]) -> Node {
  let mut item = node().id(id).w(px(10.)).h(px(10.));
  let cell = grid_cell(&mut item);
  cell.table = [row, group];
  cell.lines = spans.map(|span| [GridLine::Auto, GridLine::Span(span)]);
  item
}

#[test]
fn table_cells_take_the_free_columns_of_their_row_and_span_rows_to_the_end_of_their_group() {
  let mut style = columns(Vec::new(), Vec::new());
  style.table = Some(Box::default());
  let items = [
    spanned(2, 10, 1, [1, 4095]),
    spanned(3, 10, 1, [1, 1]),
    spanned(4, 11, 1, [1, 1]),
    spanned(5, 12, 2, [1, 1]),
    spanned(6, 12, 2, [1, 1]),
  ];
  let tree = laid_out(node().flex().child(grid(style).children(items)), 400.);
  // The span of all rows ends with its group, so the cells of the next group start in the first column.
  assert_eq!(tree.tracks(1usize).unwrap().sizes[1].len(), 3);
  assert_eq!(place(&tree, 4)[..2], [10., 10.]);
  assert_eq!(place(&tree, 2)[3], 20.);
  assert_eq!(place(&tree, 5)[..2], [0., 20.]);
}

#[test]
fn table_columns_where_no_cell_starts_merge() {
  let mut style = columns(Vec::new(), Vec::new());
  style.table = Some(Box::default());
  let items = [
    spanned(2, 10, 1, [5, 1]),
    spanned(3, 10, 1, [1, 1]),
    spanned(4, 11, 1, [1, 1]),
    spanned(5, 11, 1, [1, 1]),
  ];
  let tree = laid_out(node().flex().child(grid(style).children(items)), 400.);
  // Columns 3 to 5 of the span are one column, as in Chrome (case `s4-place` c).
  assert_eq!(tracks(&tree)[0], [10., 10., 10.]);
}

#[test]
fn tables_are_never_narrower_than_their_content_and_give_free_height_to_rows_without_one() {
  let mut style = columns(Vec::new(), Vec::new());
  style.table = Some(Box::new(GridTable {
    rows: vec![([11, 1], px(30.))],
    ..GridTable::default()
  }));
  let items = [
    spanned(2, 10, 1, [1, 1]).w(px(50.)),
    spanned(3, 11, 1, [1, 1]).w(px(50.)),
  ];
  let table = grid(style).w(px(20.)).min_h(px(100.)).children(items);
  let tree = laid_out(node().flex().flex_col().child(table), 400.);
  assert_eq!(place(&tree, 1)[2..], [50., 100.]);
  assert_eq!(tracks(&tree)[1], [70., 30.]);
}

#[test]
fn tables_measure_again_only_the_cells_that_changed() {
  let page = |room: f32, wide: f32| {
    let mut style = columns(Vec::new(), Vec::new());
    style.table = Some(Box::default());
    let cells = (0..300usize).map(|i| {
      let width = if i == 4 { wide } else { 20. };
      let content = node().w(px(width)).h(px(10.));
      let own = match i % 3 {
        0 => px_width(15.),
        _ => crate::CellWidth::Auto,
      };
      row_cell(node().id(2 + i).child(content), 10 + i as u32 / 3, own)
    });
    let mut table = grid(style).children(cells);
    table.style().sizing = Some(Rc::new(crate::Sizing {
      width_limits: None,
      key: 0,
      width: Some((crate::ContentWidth::Fit, Box::new(|found| found))),
      height: None,
      ratio: None,
      definite: false,
    }));
    table.style().align_self = Some(AlignItems::FlexStart);
    node().flex().flex_col().w(px(room)).child(table)
  };
  let mut tree = Tree::default();
  lay_out(&mut tree, page(700., 20.), 800.);
  let mut sizes = |room, wide| {
    crate::trace::take(crate::trace::Count::Size);
    lay_out(&mut tree, page(room, wide), 800.);
    crate::trace::take(crate::trace::Count::Size)
  };
  // A new room that the columns don't fill asks no cell.
  assert!(sizes(680., 20.) < 20);
  // A wider cell measures again, and the cells of its column take their heights at the new width.
  assert!(sizes(680., 40.) < 300);
  assert_eq!(place(&tree, 1)[2], 80.);
}

#[test]
fn percent_width_items_count_as_auto_in_the_min_content_of_a_wrapping_row_after_it_laid_out() {
  // Warning: the row keeps its inner width of a layout for the percent padding of its items, and a min-content width
  // that resolved their percent widths against it would be that width.
  let mut tree = Tree::default();
  tree.begin(1., 0);
  let item = words(2, &[120., 140., 90.]).w(Length::Fraction(1.));
  let row = node()
    .id(1usize)
    .flex()
    .flex_wrap()
    .w(Length::Fraction(1.))
    .child(item);
  let root = tree
    .commit_root(
      node().id(0usize).child(row).into(),
      crate::size(px(400.), px(600.)),
      1.,
    )
    .unwrap();
  let row = NodeId::from(tree.index(NodeKey::from(1usize)).unwrap() as usize);
  let mut layout = layout_tree(&mut tree, 400.);
  let space = taffy::Size {
    width: taffy::AvailableSpace::Definite(400.),
    height: taffy::AvailableSpace::Definite(600.),
  };
  taffy::compute_root_layout(&mut layout, root, space);
  let available = taffy::Size {
    width: taffy::AvailableSpace::MinContent,
    height: taffy::AvailableSpace::MaxContent,
  };
  let input = super::grid::input(
    taffy::Size::NONE,
    taffy::Size::NONE,
    available,
    RunMode::ComputeSize,
    taffy::RequestedAxis::Horizontal,
  );
  assert_eq!(layout.compute(row, input, None).size.width, 140.);
}

#[test]
fn block_spacers_in_a_column_flex_box_that_does_not_stretch_them_answer_their_height() {
  // The spacer gets its content width, and the blocks laid out in the room of the column, which the spacer kept.
  let mut column = node().id(3usize).flex().flex_col();
  column.style().align_items = Some(crate::AlignItems::FlexStart);
  column.style().spaced = true;
  let mut sizes = [f32::NAN; 10];
  (sizes[0], sizes[1], sizes[5]) = (100., 100., 50.);
  let stand = crate::StandIn {
    block: None,
    sizes,
    room: 400.,
    guess: [100., 50.],
    missed: Rc::default(),
    places: Rc::new([]),
    table: None,
  };
  let column = column.child(crate::canvas(|_, _| (), |_, _, _| {}).stand_in(stand));
  let mut tree = Tree::default();
  lay_out(&mut tree, node().id(2usize).w(px(400.)).child(column), 400.);
  assert_eq!(tree.contents(3usize)[4..6], [400., 50.]);
}

#[test]
fn compaction_keeps_the_areas_of_a_kept_grid() {
  // Boxes before the grid leave, so the grid and its items move to other slots without a new layout.
  let style = columns(vec![fixed(30.), fixed(50.)], vec![fixed(20.)]);
  let page = |kept: bool| {
    let boxes = (100usize..2200)
      .filter(|_| !kept)
      .map(|id| node().id(id).into());
    let grid: Child = match kept {
      true => Child::Kept(1usize.into()),
      false => grid(style.clone())
        .children([node().id(2usize), node().id(3usize)])
        .into(),
    };
    node()
      .id(0usize)
      .children(boxes.chain([grid]).collect::<Vec<Child>>())
      .into()
  };
  let mut tree = Tree::default();
  let viewport = crate::size(px(400.), px(600.));
  tree.begin(1., 0);
  let root = tree.commit_root(page(false), viewport, 1.).unwrap();
  let space = taffy::Size {
    width: taffy::AvailableSpace::Definite(400.),
    height: taffy::AvailableSpace::Definite(600.),
  };
  taffy::compute_root_layout(&mut layout_tree(&mut tree, 400.), root, space);
  let areas = |tree: &Tree| [2usize, 3].map(|id| tree.area(tree.index(id.into()).unwrap()));
  let before = areas(&tree);
  let index = tree.index(3usize.into()).unwrap();
  tree.begin(1., 0);
  tree.commit_root(page(true), viewport, 1.).unwrap();
  tree.bury();
  assert_ne!(tree.index(3usize.into()).unwrap(), index);
  assert_eq!(areas(&tree), before);
  assert_eq!(before, [Some([30., 20.]), Some([50., 20.])]);
}

#[test]
fn rows_that_overflow_shrink_their_items_like_taffy() {
  // Shrinks scale with the inner flex basis, and stop at the min-content width of an item.
  let mut a = words(2, &[40., 40.]);
  a.style().padding.left = px(6.).into();
  let mut b = words(3, &[20., 20., 20.]).flex_shrink(2.);
  b.style().flex_basis = px(70.).into();
  let c = words(4, &[30., 30.]).min_w(px(50.));
  let row = node()
    .id(1usize)
    .flex()
    .flex_row()
    .flex_nowrap()
    .w(px(100.))
    .h(px(20.))
    .children([a, b, c]);
  let tree = laid_out(row, 400.);
  // As in Chrome: b and c stop at their minimums, then a takes the rest of the shrink down to its own.
  assert_eq!(
    [2, 3, 4].map(|id| place(&tree, id)),
    [[0., 0., 46., 20.], [46., 0., 20., 20.], [66., 0., 50., 20.]]
  );
}
