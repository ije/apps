use super::cx::Cx;
use crate::css::properties::{Overflow, Position, Prop};
use crate::render::layout::cull;
use crate::style;
use std::{cell::Cell, rc::Rc};

type Sizes = (
  usize,
  [f32; 10],
  Option<Rc<cull::Item>>,
  Option<renderer::BlockMargins>,
);
type GridItem = (cull::Run, Rc<cull::Item>, f32, Rc<Cell<u8>>, bool);
type TableRows = (
  cull::Run,
  f32,
  (Rc<renderer::TableRun>, Rc<renderer::GridCell>),
  Rc<Cell<u8>>,
);

#[derive(Default)]
pub(super) struct Spacers {
  pub(super) sizes: Vec<Sizes>,
  pub(super) far: Vec<(usize, Option<GridItem>)>,
  pub(super) row_runs: Vec<Option<TableRows>>,
  pub(super) row_slots: Vec<usize>,
  pub(super) waits: bool,
}

impl Spacers {
  pub(super) fn grid(
    &mut self,
    cx: &Cx,
    zone: &cull::Zone,
    children: &[usize],
    shown: impl Fn(usize) -> bool,
  ) {
    let Cx {
      build,
      reader,
      style,
      units,
      ..
    } = *cx;
    let (styles, info, view) = (reader.styles, reader.info, reader.view);
    // Warning: the items of a subgrid give their sizes to the grid around it, and baselines need the boxes.
    let tracks = [Prop::GRID_TEMPLATE_COLUMNS, Prop::GRID_TEMPLATE_ROWS];
    if !(tracks.iter()).any(|&prop| style.get(prop).is_some_and(|v| v.starts_with("subgrid")))
      && ![Prop::ALIGN_ITEMS, Prop::JUSTIFY_ITEMS]
        .iter()
        .any(|&prop| style.get(prop).is_some_and(|v| v.contains("baseline")))
      && let Some(dom) = view.store.borrow().page_state(view.id)
    {
      let plain = |size: &renderer::Size<renderer::Length>| {
        [&size.width, &size.height]
          .iter()
          .all(|length| matches!(length, renderer::Length::Auto | renderer::Length::Px(_)))
      };
      for (index, &child) in children.iter().enumerate() {
        let placed = dom
          .layout
          .cull
          .placed
          .get(child)
          .copied()
          .unwrap_or_default();
        // Warning: the boxes in an item that read its area take it from the last layout, so its content sizes change
        // with its area.
        let Some(([x, y, width, height], _)) = cull::member(
          info[child],
          placed,
          dom.geometry.mirror.get(&child).filter(|_| shown(index)),
          zone,
          units.viewport[1],
          false,
        )
        .filter(|_| {
          info[child].flags & cull::READS_BLOCK == 0 && !dom.layout.cull.woke.contains(&child)
        }) else {
          continue;
        };
        let kept = match build.tree.style_of(child) {
          Some(own)
            if plain(&own.size)
              && plain(&own.min_size)
              && plain(&own.max_size)
              && !own.content_box
              && own.aspect_ratio.is_none()
              && own.sizing.is_none()
              && (own.grid.as_ref())
                .is_none_or(|grid| grid.axes.iter().all(|axis| !axis.subgrid))
              && own.cell.as_ref().is_none_or(|cell| cell.flags == 0)
              && styles.values[child]
                .get(Prop::JUSTIFY_SELF)
                .is_none_or(|v| !v.contains("baseline")) =>
          {
            let item = (
              own.cell.clone(),
              [own.margin, own.padding],
              own.border_widths,
              [own.size, own.min_size, own.max_size],
              own.overflow,
              [own.align_self, own.justify_self],
            );
            let (kept, item) = (build.tree.contents(child), Rc::new(item));
            self.sizes.push((child, kept, Some(item.clone()), None));
            Some((kept, item))
          }
          Some(_) => None,
          None => (dom.layout.cull.spaced.get(&child))
            .and_then(|kept| Some((kept.sizes, kept.item.clone()?))),
        };
        let Some((contents, item)) = kept else {
          continue;
        };
        let [_, right, _, left] = placed.2;
        let run = cull::Run {
          block: None,
          members: vec![child],
          tops: vec![[0., height]],
          top: y,
          height,
          width: width - left - right,
          contents,
          margins: [0.; 2],
          watch: Vec::new(),
          clear: 0,
        };
        self
          .far
          .push((child, Some((run, item, x, Rc::default(), false))));
      }
      self.far.sort_unstable_by_key(|far| far.0);
    }
  }

  pub(super) fn table(
    &mut self,
    cx: &Cx,
    el: &renderer::Node,
    children: &[usize],
    shown: impl Fn(usize) -> bool,
  ) {
    let Cx {
      build,
      reader,
      style,
      units,
      ..
    } = *cx;
    let (styles, info, view) = (reader.styles, reader.info, reader.view);
    let (id, doc) = (cx.id, reader.doc);
    // Runs of far rows of a table stand in for their cells. Warning: the table lays them out from what its last layout
    // kept of their cells, so only rows that share no cell with other rows qualify, and not the first and last rows,
    // which give the table its baselines, nor cells with a percent width, a min width or a scroll.
    // A table with cells that no layout placed yet builds again after its layout, so its far rows can stand in.
    let auto_table = style.get(Prop::TABLE_LAYOUT) != Some("fixed")
      && style.get(Prop::BORDER_COLLAPSE) != Some("collapse");
    self.waits = auto_table && !build.tree.contains(id);
    if auto_table
      && let Some(zone) = &build.zone
      && let Some(table) = el
        .style_ref()
        .grid
        .as_ref()
        .and_then(|grid| grid.table.as_ref())
      && let Some(dom) = view.store.borrow().page_state(view.id)
    {
      let order = &table.rows;
      let (key, cull) = (renderer::NodeKey::from(id), &dom.layout.cull);
      let (mut at, mut from, mut plain, mut waiting) = (0, 0, true, false);
      // For each row: its index, its group, its cells with what the table kept of them, and whether it is far.
      type Row = (usize, u32, Vec<(usize, [f32; 10])>, bool);
      let mut rows: Vec<Row> = Vec::new();
      for (index, &child) in children.iter().enumerate() {
        if !shown(index) {
          continue;
        }
        let ([row, group], spans, flags) = super::grid::table_cell(doc, styles, child);
        if flags != 0 {
          continue;
        }
        plain &= spans == [1, 1] && style::role(styles, child) == style::CELL;
        while order.get(at).is_some_and(|(part, _)| part[0] != row) {
          at += 1;
        }
        if rows.last().is_none_or(|last| last.0 != at) {
          let far = !rows.is_empty()
            && (styles.values[row as usize].position()).is_none_or(|v| v == Position::Static);
          rows.push((at, group, Vec::new(), far));
        }
        let value = &styles.values[child];
        let placed = cull.placed.get(child).copied().unwrap_or_default();
        let revision = cull::revision(info[child]);
        waiting |= placed.0 != revision;
        let fits = rows.last().unwrap().3
          && cull::member(
            info[child],
            placed,
            dom.geometry.mirror.get(&child),
            zone,
            units.viewport[1] * 2.,
            false,
          )
          .is_some()
          && info[child].flags & cull::READS_BLOCK == 0
          && !cull.woke.contains(&child)
          && value.get(Prop::WIDTH).is_none_or(|v| !v.contains('%'))
          && value.get(Prop::MIN_WIDTH).is_none_or(|v| v == "auto")
          && (value.overflow_x()).is_none_or(|v| matches!(v, Overflow::Visible | Overflow::Clip));
        if !fits {
          rows.last_mut().unwrap().3 = false;
          continue;
        }
        let column = rows.last().unwrap().2.len();
        // Warning: a record holds for the revision of the cell that it was made for, not for a cell of another page.
        let note = match build.tree.contains(child) {
          true => (build
            .tree
            .table_note(key, child.into(), [at, column], &mut from))
          .map(|note| {
            let mut sizes = [f32::NAN; 10];
            sizes[..7].copy_from_slice(&note);
            sizes[8..]
              .copy_from_slice(&[revision as u32, (revision >> 32) as u32].map(f32::from_bits));
            if let Some(renderer::CellWidth::Px(width)) =
              (build.tree.style_of(child)).and_then(|own| Some(own.cell.as_ref()?.width))
            {
              sizes[7] =
                renderer::to_layout_unit(f32::from_bits(width), reader.pixel_ratio).max(note[0]);
            }
            self.sizes.push((child, sizes, None, None));
            sizes
          }),
          false => (cull.spaced.get(&child))
            .map(|kept| kept.sizes)
            .filter(|sizes| {
              u64::from(sizes[8].to_bits()) | u64::from(sizes[9].to_bits()) << 32 == revision
            }),
        }
        .filter(|note| [0, 1, 3, 6].iter().all(|&at| !note[at].is_nan()));
        let last = rows.last_mut().unwrap();
        if let Some(note) = note {
          last.2.push((index, note));
        } else {
          last.3 = false;
        }
      }
      if let Some(last) = rows.last_mut() {
        last.3 = false;
      }
      let mirror = |cell: usize| dom.geometry.mirror.get(&cell).copied().unwrap_or_default();
      // Warning: a spacer moves its cells with its first one, so a run ends where a row left or joined since the last
      // layout.
      let gap = (style.get(Prop::ROW_GAP))
        .and_then(|v| units.resolve(v, 0.))
        .unwrap_or(0.);
      let next = |above: usize, below: usize| {
        let ([_, top, _, height], [_, at, ..]) = (mirror(above), mirror(below));
        (at - top - height - gap).abs() < 0.05
      };
      let mut start = 0;
      while plain && start < rows.len() {
        let mut end = start;
        while (rows.get(end)).is_some_and(|row| {
          row.3
            && end - start < usize::from(u16::MAX)
            && row.1 == rows[start].1
            && row.0 == rows[start].0 + end - start
            && (end == start || next(children[rows[end - 1].2[0].0], children[row.2[0].0]))
        }) {
          end += 1;
        }
        if end == start {
          start += 1;
          continue;
        }
        let run = &rows[start..end];
        start = end;
        let mut columns = vec![[f32::NAN; 4]; run.iter().map(|row| row.2.len()).max().unwrap_or(1)];
        let mut same = true;
        for row in run {
          for (column, &(_, note)) in row.2.iter().enumerate() {
            let wanted = note[7];
            let [min, max, area, want] = &mut columns[column];
            let most = if wanted.is_nan() {
              note[1]
            } else {
              note[0].max(wanted)
            };
            *min = if min.is_nan() {
              note[0]
            } else {
              min.max(note[0])
            };
            *max = if max.is_nan() { most } else { max.max(most) };
            *want = if want.is_nan() {
              wanted
            } else {
              want.max(wanted)
            };
            same &= area.is_nan() || *area == note[3];
            *area = note[3];
          }
        }
        if !same {
          continue;
        }
        if self.row_slots.is_empty() {
          self.row_slots.resize(children.len(), 0);
        }
        let cells: Vec<usize> = run
          .iter()
          .flat_map(|row| &row.2)
          .map(|&(index, _)| {
            self.row_slots[index] = self.row_runs.len() + 1;
            children[index]
          })
          .collect();
        let [left, top, ..] = mirror(cells[0]);
        let [x, bottom] = cells.iter().fold([left, top], |[left, bottom], &cell| {
          let [x, y, _, height] = mirror(cell);
          [left.min(x), bottom.max(y + height)]
        });
        let mut contents = [f32::NAN; 10];
        contents[5] = bottom - top;
        let cell = renderer::GridCell {
          lines: [
            [
              renderer::GridLine::Auto,
              renderer::GridLine::Span(columns.len() as u16),
            ],
            [
              renderer::GridLine::Auto,
              renderer::GridLine::Span(run.len() as u16),
            ],
          ],
          table: order[run[0].0].0,
          ..Default::default()
        };
        let record = renderer::TableRun {
          columns,
          heights: run.iter().map(|row| row.2[0].1[6]).collect(),
        };
        self.row_runs.push(Some((
          cull::Run {
            block: None,
            tops: (cells.iter())
              .map(|&cell| [mirror(cell)[1] - top, mirror(cell)[3]])
              .collect(),
            members: cells,
            top,
            height: bottom - top,
            width: 0.,
            contents,
            margins: [0.; 2],
            watch: Vec::new(),
            clear: 0,
          },
          x,
          (Rc::new(record), Rc::new(cell)),
          Rc::default(),
        )));
      }
      self.waits |= waiting;
    }
  }
}
