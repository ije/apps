use super::super::STACK_LIMIT;
use super::super::columns::{column_set, columns};
use super::super::kept::hashed;
use super::super::margin::{clear_bits, in_flow, inline_fade, run_cuts};
use super::super::{Build, element};
use super::create;
use super::cx::{Carry, Cx, Frame, spread};
use crate::css;
use crate::css::properties::{Display, Overflow, Position, Prop};
use crate::render::{
  layout::cull,
  paint::{Reach, text::InlineText},
};
use crate::style::{self};
use renderer::{Child, px, relative};
use std::rc::Rc;

/// Places the children of a block, flex or grid box.
// Inlined into create, so the stack check below runs in the frame of create, as one level of boxes.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn children(
  cx: &Cx<'_>,
  fr: &Frame,
  mut el: renderer::Node,
  carry: &mut Carry,
  own: Option<[f32; 2]>,
  preserve: bool,
  cut_parts: &mut Vec<(usize, usize, crate::render::paint::Piece)>,
  reach: &mut Reach,
) -> renderer::Node {
  let Cx {
    reader,
    build,
    id,
    style,
    units,
    parsed,
    display,
    position: _,
    containing,
    container,
    flow,
    multicol,
    flat,
    cuts,
    cut_pseudos,
    all_inline,
    line_justify,
    rtl,
    ref hit,
    flexbox,
    ..
  } = *cx;
  let Build {
    blocks: _,
    doc,
    info,
    measured,
    styles,
    text: _,
    top_layer,
    view,
    flex_parent,
    ..
  } = *reader;
  let Carry {
    items,
    lines,
    static_anchor,
    pseudo_atoms,
    ..
  } = carry;
  let Frame {
    padding, borders, ..
  } = *fr;
  let content_box = || fr.content_box(cx);
  let (line_height, made) = (parsed.line_height, parsed.made);
  let content = content_box();
  let container = own.unwrap_or(container);
  let role = style::role(styles, id);
  let table = style::table_box(role);
  let mut children = flat.to_vec();
  // Each level of boxes takes the frames of create and its stages, so levels past the stack budget are not drawn.
  let marker = 0u8;
  if (&raw const marker as usize) < STACK_LIMIT.with(|limit| *limit) {
    children.clear();
  }
  if build.grid_parent && table {
    el = super::grid::table_children(cx, fr, el, &mut children);
  } else if flexbox || build.grid_parent {
    let order = |child: &usize| {
      styles.values[*child]
        .get(Prop::ORDER)
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0)
    };
    if children.iter().any(|child| order(child) != 0) {
      children.sort_by_key(order);
    }
  }
  let inline_element = |child: Option<&usize>| {
    child.is_some_and(|&child| {
      let node = &doc.nodes[child];
      node.tag == "#text" && !node.text.trim_ascii().is_empty()
        || !node.tag.starts_with('#') && node.tag != "br" && cx.inline_level(child)
    })
  };
  let multicol = columns(
    style,
    &units,
    content[0],
    [build.sized_area, build.sized_parent],
  )
  .filter(|_| multicol);
  let mut line_strut = false;
  let open_line = |decoration: renderer::Node, line_strut: &mut bool| {
    let (first, rest, aligned) = cx.with_strut(decoration.into(), line_justify);
    *line_strut = aligned;
    let mut next = renderer::node()
      .flex()
      .flex_row()
      .flex_wrap()
      .child(first)
      .children(rest);
    next.style().justify_content = line_justify;
    next.style().align_items = Some(renderer::AlignItems::Baseline);
    next.style().inline = renderer::Inline::Lines;
    next
  };
  let [lead, tail] = std::mem::take(lines);
  let mut line = None;
  if let Some(lead) = lead {
    line = Some(open_line(lead, &mut line_strut));
  }
  let mut lone = (0, None);
  let mut joined = usize::MAX;
  let mut floating = Vec::new();
  let columns = multicol.filter(|_| flow && !all_inline);
  let mut collected: Vec<(Option<usize>, Child)> = Vec::new();
  let shown = |index: usize| {
    // Columns only size and paint the cells of a table.
    if table
      && (matches!(doc.nodes[children[index]].tag.as_str(), "col" | "colgroup")
        || styles.values[children[index]]
          .display()
          .is_some_and(|v| matches!(v, Display::TableColumn | Display::TableColumnGroup)))
    {
      return false;
    }
    let child = &doc.nodes[children[index]];
    if (flexbox || build.grid_parent) && matches!(child.tag.as_str(), "#text" | "br") {
      return measured.borrow().text_item(doc, children[index], preserve);
    }
    // A plain block is an element, and its flags are closer than its node.
    if info[children[index]].flags & cull::PLAIN_BLOCK != 0 {
      return true;
    }
    preserve
      || !(child.tag == "#text" && child.text.trim_ascii().is_empty())
      || flow
        && inline_element(index.checked_sub(1).and_then(|index| children.get(index)))
        && inline_element(children.get(index + 1))
  };
  let wrap = display == Display::Flex
    && style.get(Prop::FLEX_DIRECTION).is_none_or(|v| v == "row")
    && style.get(Prop::FLEX_WRAP).is_some_and(|v| v == "wrap")
    && style
      .get(Prop::ALIGN_CONTENT)
      .is_none_or(|v| matches!(v, "normal" | "stretch" | "flex-start" | "start"))
    && style
      .get(Prop::ALIGN_ITEMS)
      .is_none_or(|v| !v.contains("baseline"))
    && [Prop::HEIGHT, Prop::MIN_HEIGHT, Prop::MAX_HEIGHT]
      .into_iter()
      .all(|name| {
        style
          .get(name)
          .is_none_or(|v| matches!(v, "auto" | "none" | "0" | "0px"))
      })
    && !flex_parent
    && info[id].flags & cull::CHILDREN_CHANGED == 0;
  let stacks = columns.is_none()
    && !all_inline
    && display != Display::Inline
    && if flexbox {
      // An ordered pseudo-element goes between the children, maybe inside a run.
      items.iter().flatten().all(|(order, ..)| *order == 0)
        && (wrap
          || style
            .get(Prop::FLEX_DIRECTION)
            .is_some_and(|v| v == "column")
            && style.get(Prop::FLEX_WRAP).is_none_or(|v| v == "nowrap")
            && style
              .get(Prop::JUSTIFY_CONTENT)
              .is_none_or(|v| matches!(v, "normal" | "flex-start" | "start" | "stretch")))
    } else {
      // Floats are uncullable, so a run of blocks becomes a spacer only between them.
      flow
    };
  *reach = if info[id].flags & cull::MOVES_CONTENT != 0 {
    Reach::Moves
  } else if stacks && (!flexbox || wrap) {
    Reach::Stacks
  } else if stacks {
    Reach::Column
  } else {
    Reach::Plain
  };
  // Warning: only table row runs verify their column widths after an ancestor changes shape.
  let stable_zone = build.zone.as_ref().filter(|zone| !zone.reshaped);
  let stack = stable_zone.cloned().filter(|_| stacks);
  #[cfg(debug_assertions)]
  let checked = build
    .checking
    .then(|| view.kept.borrow().get(&id).map(|kept| kept.plan.clone()))
    .flatten();
  #[cfg(debug_assertions)]
  let mut culled_ids = Vec::new();
  let mut plan = None;
  let mut spacers = super::spacers::Spacers::default();
  let mut cells = Vec::new();
  if let Some(zone) = stack {
    let store = view.store.borrow();
    if let Some(dom) = store.page_state(view.id)
      && let Some(&[left, ..]) = dom.geometry.mirror.get(&id)
      && let Some(&[width, _]) = dom.layout.cull.widths.get(&id)
    {
      let gap = if flexbox {
        style
          .get(Prop::ROW_GAP)
          .and_then(|v| units.resolve(v, containing[0]))
          .unwrap_or(0.)
          .max(0.)
      } else {
        0.
      };
      let (slots, mut runs) = if wrap {
        cull::lines(
          &children,
          |index| shown(index) && info[children[index]].flags & cull::OUT_OF_FLOW == 0,
          |child| {
            let placed = *dom.layout.cull.placed.get(child)?;
            let bounds = dom.geometry.mirror.get(&child)?;
            let [top, _, bottom, left] = placed.2;
            let member = cull::member(
              info[child],
              placed,
              Some(bounds),
              &zone,
              units.viewport[1],
              false,
            );
            Some((
              member.is_some(),
              [
                bounds[0] - left,
                bounds[1] - top,
                bounds[0] - left + placed.1[0],
                bounds[1] + bounds[3] + bottom,
              ],
            ))
          },
          gap,
        )
      } else {
        cull::plan(
          &children,
          shown,
          |child| {
            // Warning: a block spacer loses a nested table's intrinsic widths when its outer row moves.
            if dom.layout.cull.woke.contains(&child)
              || role == style::CELL && style::table_box(style::role(styles, child))
            {
              return None;
            }
            let (bounds, margins) = cull::member(
              info[child],
              dom
                .layout
                .cull
                .placed
                .get(child)
                .copied()
                .unwrap_or_default(),
              dom.geometry.mirror.get(&child),
              &zone,
              units.viewport[1],
              flexbox,
            )?;
            let block = if flexbox {
              None
            } else if build.tree.contains(child) {
              Some(build.tree.block_margins(child)?)
            } else {
              Some(dom.layout.cull.spaced.get(&child)?.block?)
            };
            Some((bounds, margins, clear_bits(&styles.values[child]), block))
          },
          gap,
        )
      };
      if wrap {
        let mut watch = Vec::new();
        for (index, &child) in children.iter().enumerate() {
          match slots[index] {
            0 => {
              let placed = dom
                .layout
                .cull
                .placed
                .get(child)
                .copied()
                .unwrap_or_default();
              if placed.0 != cull::revision(info[child]) {
                watch.push((child, placed.1[0]));
              }
            }
            slot => {
              if let Some(run) = runs[slot - 1]
                .as_mut()
                .filter(|run| run.members[0] == child)
              {
                run.width = width;
                run.watch = std::mem::take(&mut watch);
              }
            }
          }
        }
      }
      // The x of the content: the box moves its blocks, and so does its own scroll.
      let x = left + f32::from(dom.geometry.mirror_offset(id).x);
      let cull = &dom.layout.cull;
      for run in runs.iter_mut().flatten() {
        // Wrapped lines have the min-content width of their widest item, but no widths of one line.
        let mut sizes = [0.; 10];
        if wrap {
          sizes[1..3].fill(f32::NAN);
        }
        sizes[3] = f32::INFINITY;
        sizes[4..].fill(f32::NAN);
        for &member in &run.members {
          let sides = (cull.placed.get(member)).map_or(0., |placed| placed.2[1] + placed.2[3]);
          let kept = match build.tree.contains(member) {
            true => {
              let kept = build.tree.contents(member);
              let block = run.block.and_then(|_| build.tree.block_margins(member));
              spacers.sizes.push((member, kept, None, block));
              kept
            }
            false => (cull.spaced.get(&member)).map_or([f32::NAN; 10], |kept| kept.sizes),
          };
          let widths = kept.map(|width| width + sides);
          let [min, max, fit, room, ..] = &mut sizes;
          for (kept, width) in [min, max, fit].into_iter().zip(widths) {
            *kept = match kept.is_nan() || width.is_nan() {
              true => f32::NAN,
              false => kept.max(width),
            };
          }
          *room = match room.is_infinite() || (*room - widths[3]).abs() <= 0.01 {
            true => widths[3],
            false => f32::NAN,
          };
        }
        sizes[5] = run.height;
        run.contents = sizes;
      }
      if !runs.is_empty() {
        plan = Some((slots, runs, (x, (id, width), wrap), zone));
      }
    }
  }
  if build.grid_parent {
    if table {
      spacers.table(cx, &el, &children, shown);
    } else if let Some(zone) = stable_zone {
      spacers.grid(cx, zone, &children, shown);
    }
  }
  let super::spacers::Spacers {
    sizes: spaced,
    mut far,
    mut row_runs,
    mut row_slots,
    waits,
    ..
  } = spacers;
  // The debug check of a kept table adds the watcher of the build that it keeps.
  #[cfg(debug_assertions)]
  let waits = {
    let waits = checked
      .as_ref()
      .map_or(waits, |ids| ids.binary_search(&id).is_ok());
    if waits {
      culled_ids.push(id);
    }
    waits
  };
  if waits {
    el = el.child(crate::render::paint::spacer::rows(
      id,
      build.ancestors.clone(),
      view.clone(),
    ));
  }
  // Warning: a spacer that missed a question wakes, so its boxes stand in again only when their last layout answered
  // it, or each build wakes them again.
  if !spaced.is_empty() || plan.is_some() || !far.is_empty() || !row_runs.is_empty() {
    #[cfg(debug_assertions)]
    let checking = build.checking;
    #[cfg(not(debug_assertions))]
    let checking = false;
    let mut store = view.store.borrow_mut();
    let kept = &mut store.state(view.id).layout.cull.spaced;
    for (member, sizes, item, block) in spaced {
      let kept = kept.entry(member).or_default();
      kept.sizes = sizes;
      kept.block = block;
      kept.item = item.or(kept.item.take());
    }
    let mut missed = |member: usize, sizes: &[f32; 10]| {
      let missed = kept.entry(member).or_default().missed.clone();
      let known = |at: usize| !sizes[at].is_nan();
      let answers = [
        known(0),
        known(1),
        known(0) && known(1) || known(2),
        known(5),
      ];
      let woke = (0..4).any(|bit| missed.get() & 1 << bit != 0 && !answers[bit]);
      if !woke && !checking {
        missed.set(0);
      }
      (!woke).then_some(missed)
    };
    if let Some((slots, runs, _, zone)) = plan.as_mut() {
      // Warning: a grid or shrink-to-fit box can need the widths of a fully clipped subtree.
      // A spacer without those widths would wake and force another layout in the same frame.
      let needs_widths = build.area && zone.top >= zone.bottom;
      for run in &mut *runs {
        let cell = run
          .as_ref()
          .filter(|run| !needs_widths || run.contents[..2].iter().all(|width| !width.is_nan()))
          .and_then(|run| missed(run.members[0], &run.contents));
        if cell.is_none() {
          *run = None;
        }
        cells.push(cell);
      }
      for slot in slots {
        if *slot != 0 && cells[*slot - 1].is_none() {
          *slot = 0;
        }
      }
    }
    far.retain_mut(|(child, far)| {
      let cell = (far.as_ref()).and_then(|(run, ..)| missed(*child, &run.contents));
      if let (Some(cell), Some(far)) = (cell.clone(), far.as_mut()) {
        far.3 = cell;
      }
      cell.is_some()
    });
    for run in &mut row_runs {
      match run
        .as_mut()
        .map(|run| (missed(run.0.members[0], &run.0.contents), run))
      {
        Some((Some(cell), run)) => run.3 = cell,
        Some((None, _)) => *run = None,
        None => {}
      }
    }
    for slot in &mut row_slots {
      if *slot != 0 && row_runs[*slot - 1].is_none() {
        *slot = 0;
      }
    }
    // A grid that builds again in each frame, like one around an animation, keeps the spacers of its far items.
    if !checking && let Some(zone) = stable_zone {
      for (child, far) in &mut far {
        let Some((run, item, _, _, same)) = far else {
          continue;
        };
        // A spacer moves with its place in the window, so it keeps no record of that place.
        let built = hashed((
          [run.height, run.width].map(f32::to_bits),
          run.contents.map(f32::to_bits),
          Rc::as_ptr(item),
          &zone.clips,
          build.ancestors.iter().collect::<Vec<_>>(),
        ));
        *same = std::mem::replace(&mut kept.entry(*child).or_default().built, built) == built
          && build
            .tree
            .contains(renderer::NodeKey(1 << 63 | *child as u64));
      }
    }
  }
  // Only a box that confines can hold boxes whose changes don't reach it.
  if stable_zone.is_some() || !row_slots.is_empty() {
    let confines = |child: &usize| info[*child].flags & cull::CONFINES != 0;
    let mut set = view.culled.borrow_mut();
    for child in children.iter().filter(|child| confines(child)) {
      set.remove(child);
    }
    if let Some((_, runs, ..)) = &plan {
      set.extend(
        runs
          .iter()
          .flatten()
          .flat_map(|run| &run.members)
          .filter(|child| confines(child)),
      );
    }
    set.extend(far.iter().map(|far| far.0).filter(confines));
    set.extend(
      children
        .iter()
        .zip(&row_slots)
        .filter_map(|(child, &slot)| (slot != 0 && confines(child)).then_some(*child)),
    );
  }
  macro_rules! place {
    ($element:expr, $child:expr) => {{
      let element: renderer::Child = $element.into();
      if std::mem::take(&mut carry.strut_next) && columns.is_none() {
        el = el.child(cx.strut());
      }
      if std::mem::take(&mut carry.strut_due) {
        el = el.child(cx.strut());
      }
      match columns {
        Some(_) => collected.push(($child, element)),
        None => el.push(element),
      }
    }};
  }
  let line_break = || {
    let mut el = renderer::node().w_full();
    el.style().align_self = Some(renderer::AlignItems::FlexStart);
    el
  };
  let hangs = flow
    && !preserve
    && style
      .get(Prop::WHITE_SPACE)
      .is_none_or(|value| value != "nowrap")
    && style
      .get(Prop::TEXT_WRAP)
      .is_none_or(|value| !value.contains("nowrap"));
  let replaced: usize = row_runs
    .iter()
    .flatten()
    .map(|run| run.0.members.len() - 1)
    .sum();
  el.reserve(children.len() - replaced);
  let (mut seen, mut flowed) = (0, false);
  if children.len() == flat.len() {
    for &(cut, from, to) in cuts {
      let mut at = from;
      while at < to {
        let blocky = |child: usize| {
          !cx.in_run(child) && !cx.floated(child) && info[child].flags & cull::OUT_OF_FLOW == 0
        };
        if !blocky(children[at]) {
          at += 1;
          continue;
        }
        let mut last = at;
        while last + 1 < to && (blocky(children[last + 1]) || !cx.in_run(children[last + 1])) {
          last += 1;
        }
        while !blocky(children[last]) {
          last -= 1;
        }
        let key = |at: usize| match cut_pseudos.binary_search_by_key(&at, |part| part.0) {
          Ok(found) => {
            crate::render::inline::atom_key(children[at], cut_pseudos[found].1 as u8 + 1)
          }
          Err(_) => children[at],
        };
        cut_parts.push((
          cut,
          2 * at + 1,
          crate::render::paint::Piece::Blocks(key(at), key(last), {
            let last = children[last];
            styles.lengths[last].edges(&styles.values[last], css::properties::MARGIN, 0.)[2]
          }),
        ));
        at = last + 1;
      }
    }
  }
  // A spliced box, and an inline box in the text, has no box of its own, so its blocks and atoms take its
  // opacity.
  let fade = |child: usize| inline_fade(doc, styles, child, id);
  let faded = |child: usize, element: Child| {
    let fade = fade(child);
    match fade < 1. {
      true => renderer::node()
        .flex()
        .flex_col()
        .child(element)
        .hooks(crate::render::paint::Effected {
          effect: renderer::PaintEffect {
            opacity: fade,
            ..Default::default()
          },
          backdrop: None,
        })
        .into(),
      false => element,
    }
  };
  let (mut run_end, mut tried) = (0, 0);
  for index in 0..=children.len() {
    if index < run_end {
      continue;
    }
    let child = children.get(index).copied();
    let paragraphs = index >= tried && flow && !all_inline && !flexbox && line.is_none();
    // The edges of spliced boxes next to a block and no other line take a line of their own.
    let edges = if paragraphs
      && !cuts.is_empty()
      && child.is_none_or(|child| !cx.in_run(child))
      && (index == 0 || !cx.in_run(children[index - 1]))
    {
      run_cuts(build, cuts, &children, [index, index], |child| {
        cx.in_run(child)
      })
    } else {
      Vec::new()
    };
    if paragraphs && (child.is_some_and(|child| cx.in_run(child)) || !edges.is_empty()) {
      let end = index
        + children[index..]
          .iter()
          .take_while(|&&kid| cx.in_run(kid) || cx.floated(kid))
          .count();
      tried = end;
      let run = &children[index..end];
      let (found, parts) = cx.run_text(index, end);
      if let Some(data) = found {
        #[cfg(debug_assertions)]
        reader.extra.set(super::super::kept::hashed((
          reader.extra.get(),
          &*data.text,
        )));
        cut_parts.extend(
          (parts.iter())
            .map(|&(cut, _)| (cut, 2 * index, crate::render::paint::Piece::Text(data.key))),
        );

        let content = content_box();
        let mut atom_elements: Vec<Child> = data
          .atoms
          .iter()
          .map(|atom| match atom.pseudo {
            0 => element(build, atom.node, content, container),
            pseudo => pseudo_atoms[usize::from(pseudo - 1)]
              .take()
              .unwrap_or_default()
              .into(),
          })
          .collect();
        let atom_slots: Rc<[crate::render::paint::text::AtomSlot]> = data
          .atoms
          .iter()
          .zip(&mut atom_elements)
          .map(|(atom, child)| cx.atom_slot(atom, child))
          .collect();
        let marks: Rc<[_]> = data.marks.iter().map(|_| Default::default()).collect();
        let (justify, last) = crate::style::row_aligns(style, rtl);
        let plaintext = last.is_none()
          && style
            .get(Prop::TEXT_ALIGN)
            .is_none_or(|value| value == "start")
          && crate::style::plaintext(doc, styles, id);
        let mut paragraph = renderer::Node::from(InlineText {
          data: data.clone(),
          mixed: data.mixed(build.text),
          columned: build.columned || multicol.is_some(),
          atoms: atom_slots.clone(),
          marks: Rc::clone(&marks),
          view: view.clone(),
          shaped: Default::default(),
          prepainted: Default::default(),
          rtl,
          plaintext,
          justify,
          last,
          reversed: style.get(Prop::WRITING_MODE) == Some("vertical-lr"),
          room: cx.margin_room(&data, id),
        });
        // Text keeps its box when runs come before it, so it can stay a scroll anchor.
        paragraph = paragraph.id(("inline-run", data.key));
        paragraph.style().flow = renderer::Flow::BLOCK;
        paragraph.style().float_offsets = data.float_offsets();
        if last.is_some() || justify[1] || plaintext {
          paragraph.style().flex_grow = 1.;
        }
        if data.greedy {
          paragraph
            .text_style()
            .set_text_wrap(renderer::TextWrap::Wrap);
        }
        // Lines with percent atoms are as wide as the block, since their max-content counts the percentages as `auto`.
        if atom_slots.iter().any(|slot| slot.percent) {
          paragraph = paragraph.w(relative(1.));
        }
        paragraph = cx.add_atoms(paragraph, &data, atom_elements);
        let mut block = renderer::node()
          .flex()
          .flex_col()
          .child(paragraph.min_w(px(0.)).max_w(relative(1.)).flex_shrink(1.));
        block.style().flow = renderer::Flow::BLOCK;
        if !data.floats.is_empty() {
          block.style().inline = renderer::Inline::Lines;
        }
        let struts = (
          std::mem::take(&mut carry.strut_due),
          std::mem::take(&mut carry.strut_next),
        );
        // Floats of the line come first, so layout places them before it.
        for &(kid, _) in &data.floats {
          place!(
            super::paragraph::float_box(cx, kid, content_box()),
            Some(kid)
          );
        }
        place!(
          block.children(super::paragraph::beside(cx, fr, &data, &marks, [0.; 4])),
          None
        );
        (carry.strut_due, carry.strut_next) = struts;
        if !run.is_empty() {
          run_end = end;
          continue;
        }
      } else {
        // A run that lays out as boxes gives the spliced boxes in it the bounds of their boxes.
        for &(cut, from, to) in cuts {
          let nodes: Vec<usize> = (from.max(index)..to.min(end))
            .map(|at| children[at])
            .collect();
          if !nodes.is_empty() {
            cut_parts.push((cut, 2 * index, crate::render::paint::Piece::Nodes(nodes)));
          }
        }
      }
    }
    let Some(child) = child else {
      break;
    };
    if let Ok(found) = cut_pseudos.binary_search_by_key(&index, |part| part.0) {
      if let Some(open) = line.take() {
        place!(open, None);
      }
      let part = cut_pseudos[found].1;
      let decoration = create(build, child, content_box(), container, Some(part));
      // The pseudo-element is in its box, which `faded` leaves out.
      let fade = crate::render::effects::opacity(&styles.values[child]);
      let decoration = match fade < 1. {
        true => renderer::node()
          .flex()
          .flex_col()
          .child(decoration)
          .hooks(crate::render::paint::Effected {
            effect: renderer::PaintEffect {
              opacity: fade,
              ..Default::default()
            },
            backdrop: None,
          })
          .into(),
        false => decoration,
      };
      place!(faded(child, decoration), None);
      continue;
    }
    // Flex places a pseudo-element before the children of a higher order, and `::before` also before
    // those of its own.
    if (flexbox || build.grid_parent) && items.iter().any(Option::is_some) {
      let order = styles.values[child]
        .get(Prop::ORDER)
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
      let first = usize::from(
        items[1]
          .as_ref()
          .zip(items[0].as_ref())
          .is_some_and(|((after, ..), (before, ..))| after < before),
      );
      for pending in [first, 1 - first] {
        if items[pending]
          .as_ref()
          .is_some_and(|(own, ..)| *own < order || pending == 0 && *own == order)
          && let Some((_, decoration, _)) = items[pending].take()
        {
          place!(decoration, None);
        }
      }
    }
    if index != joined && shown(index) {
      // Consecutive boxes in a row without a cell form the normal flow of one anonymous cell.
      if table
        && build.grid_parent
        && !matches!(style::role(styles, child), style::CELL | style::CAPTION)
        && info[child].flags & cull::OUT_OF_FLOW == 0
      {
        let keys = super::grid::table_cell(doc, styles, child).0;
        let flow = Build {
          ancestors: build.ancestors.clone(),
          flex_parent: false,
          grid_parent: false,
          perspective: build.perspective.clone(),
          zone: build.zone.clone(),
          #[cfg(debug_assertions)]
          extra: Default::default(),
          #[cfg(debug_assertions)]
          plan: Default::default(),
          ..*build
        };
        let mut cell = renderer::node().flex().flex_col();
        cell.style().cell = Some(Rc::new(renderer::GridCell {
          table: keys,
          ..Default::default()
        }));
        cell.style().align_self = Some(renderer::AlignItems::Baseline);
        let mut inline: Option<renderer::Node> = None;
        for (at, &kid) in children.iter().enumerate().skip(index) {
          if !shown(at) {
            continue;
          }
          if matches!(style::role(styles, kid), style::CELL | style::CAPTION)
            || info[kid].flags & cull::OUT_OF_FLOW != 0
            || super::grid::table_cell(doc, styles, kid).0 != keys
          {
            break;
          }
          run_end = at + 1;
          let item = element(&flow, kid, content, container);
          if cx.inline_level(kid) {
            let line = inline.get_or_insert_with(|| {
              let mut line = renderer::node().flex().flex_row().flex_wrap();
              line.style().align_items = Some(renderer::AlignItems::Baseline);
              line.style().inline = renderer::Inline::Lines;
              line
            });
            line.push(item);
          } else {
            if let Some(line) = inline.take() {
              cell.push(line);
            }
            cell.push(item);
          }
        }
        place!(cell.children(inline), None);
        continue;
      }
      if let Some((slots, runs, then, zone)) = plan.as_mut()
        && let Some(&slot) = slots.get(index).filter(|&&slot| slot > 0)
      {
        if let Some(run) = runs[slot - 1].take()
          && let Some(missed) = cells[slot - 1].take()
        {
          let (x, parent, wrap) = *then;
          build.note_spacers([true, false]);
          #[cfg(debug_assertions)]
          culled_ids.extend(&run.members);
          if let Some(open) = line.take() {
            place!(open, None);
          }
          place!(
            crate::render::paint::spacer::spacer(
              run,
              build.ancestors.clone(),
              (x, Some(parent), wrap),
              zone.clone(),
              view.clone(),
              None,
              missed,
              None
            ),
            None
          );
        }
        continue;
      }
      if let Some(&slot) = row_slots.get(index).filter(|&&slot| slot != 0) {
        if let Some((run, x, table, missed)) = row_runs[slot - 1].take()
          && let Some(zone) = &build.zone
        {
          build.note_spacers([false, true]);
          #[cfg(debug_assertions)]
          culled_ids.extend(&run.members);
          place!(
            crate::render::paint::spacer::spacer(
              run,
              build.ancestors.clone(),
              (x, None, false),
              zone.clone(),
              view.clone(),
              None,
              missed,
              Some(table),
            ),
            None
          );
        }
        continue;
      }
      if let Ok(at) = far.binary_search_by_key(&child, |far| far.0)
        && let Some((run, item, x, missed, same)) = far[at].1.take()
        && let Some(zone) = &build.zone
      {
        build.note_spacers([true, false]);
        #[cfg(debug_assertions)]
        culled_ids.push(child);
        let spacer = match same {
          true => Child::Kept(renderer::NodeKey(1 << 63 | child as u64)),
          false => crate::render::paint::spacer::spacer(
            run,
            build.ancestors.clone(),
            (x, None, false),
            zone.clone(),
            view.clone(),
            Some(item),
            missed,
            None,
          ),
        };
        place!(spacer, None);
        continue;
      }
      if top_layer.contains(&child) {
        continue;
      }
      #[cfg(debug_assertions)]
      if checked
        .as_ref()
        .is_some_and(|ids| ids.binary_search(&child).is_ok())
      {
        continue;
      }
      // The containing block of a positioned child is the padding box.
      let positioned = match styles.values[child].position() {
        Some(Position::Absolute) => made.absolute,
        Some(Position::Fixed) => made.fixed,
        _ => false,
      };
      let containing = if positioned {
        [
          content[0] + padding[1] + padding[3],
          content[1] + padding[0] + padding[2],
        ]
      } else if (build.grid_parent || build.sized_parent)
        && info[child].flags & cull::READS_BLOCK != 0
      {
        // Layout gives the area of an item, and the width of a box with a content keyword width, so a child that
        // reads it builds again when its last layout changes it.
        let area = reader
          .inputs()
          .grid_area(view.store.borrow().page_state(view.id), child);
        area.unwrap_or(content)
      } else if let Some((count, gap, ..)) = columns {
        // Boxes in columns take percentages from the width of a column.
        let count = count as f32;
        [
          ((content[0] - gap * (count - 1.)) / count).max(0.),
          content[1],
        ]
      } else {
        content
      };
      let child_element = element(build, child, containing, container);
      let child_element = match cx.inline_level(child)
        || cx.floated(child)
        || info[child].flags & cull::OUT_OF_FLOW != 0
      {
        true => child_element,
        false => faded(child, child_element),
      };
      let out_of_flow = styles.values[child]
        .position()
        .is_some_and(Position::is_absolute);
      let child_style = &styles.values[child];
      let child_element = match children.get(index + 1) {
        Some(&next)
          if hangs
            && !out_of_flow
            && !cx.floated(child)
            && cx.percent_width(&child_element).is_none()
            && doc.nodes[next].tag == "#text"
            && doc.nodes[next].text.trim_ascii().is_empty()
            && shown(index + 1) =>
        {
          joined = index + 1;
          let mut child_element = child_element;
          let mut space = element(build, next, content, container);
          if let renderer::Child::Node(node) = &mut space {
            node.style().flex_shrink = 1e6;
          }
          let mut joint = renderer::node().flex().flex_row().flex_shrink(1.);
          joint.style().align_items = Some(renderer::AlignItems::Baseline);
          joint.style().align_self = cx.align_of(&mut child_element);
          joint.style().inline = renderer::Inline::Hangs;
          joint.child(child_element).child(space).into()
        }
        // A space of its own also hangs at the end of a line.
        _ if hangs
          && doc.nodes[child].tag == "#text"
          && doc.nodes[child].text.trim_ascii().is_empty() =>
        {
          let mut space = child_element;
          if let renderer::Child::Node(node) = &mut space {
            node.style().inline = renderer::Inline::Hangs;
          }
          space
        }
        _ => child_element,
      };
      // A float is a box of the column, and layout places it beside the lines and blocks after it.
      if cx.floated(child) {
        if let Some(open) = line.take() {
          place!(open, None);
        }
        place!(child_element, None);
        continue;
      }
      if flow
        && child_style.position().is_some_and(Position::is_absolute)
        && child_style.display() != Some(Display::None)
        && [[Prop::LEFT, Prop::RIGHT], [Prop::TOP, Prop::BOTTOM]]
          .iter()
          .any(|axis| {
            axis
              .iter()
              .all(|prop| child_style.get(*prop).is_none_or(|value| value == "auto"))
          })
      {
        let block = child_style
          .display()
          .is_some_and(|value| !value.is_inline())
          && !child_style.contains(Prop::INTERNAL_STATIC_INLINE);
        let mut placeholder = super::super::query::static_mark(child, false)
          .flex_shrink_0()
          .h(px(
            if block
              && (line.is_some()
                || all_inline && {
                  for &other in &children[seen..index] {
                    flowed |= in_flow(doc, info, other);
                  }
                  seen = index;
                  flowed
                })
            {
              units.font.lh
            } else {
              0.
            },
          ));
        placeholder.style().align_self = Some(renderer::AlignItems::FlexStart);
        match line.take() {
          Some(open) => line = Some(open.child(placeholder)),
          None => place!(placeholder, None),
        }
      }
      if flow
        && !all_inline
        && line.is_none()
        && !out_of_flow
        && crate::render::inline::makes_no_line(doc, styles, child)
      {
        let mut row = renderer::node().flex().flex_row().child(child_element);
        row.style().collapse = renderer::Collapse::EMPTY_LINE;
        place!(row, None);
      } else if flow && !all_inline && cx.inline_level(child) && !out_of_flow {
        let mut next = match line.take() {
          Some(open) if std::mem::take(&mut line_strut) => {
            open.child(cx.strut()).child(child_element)
          }
          // Like a line box, each row has the strut, also a row that starts inside an inline element.
          Some(open) if !doc.nodes[child].tag.starts_with('#') => {
            let (first, rest, _) = cx.with_strut(child_element, line_justify);
            open.child(first).children(rest)
          }
          Some(open) => open.child(child_element),
          None if doc.nodes[child].tag != "br" => {
            let (first, rest, aligned) = cx.with_strut(child_element, line_justify);
            line_strut = aligned;
            renderer::node()
              .flex()
              .flex_row()
              .flex_wrap()
              .child(first)
              .children(rest)
          }
          None => renderer::node()
            .flex()
            .flex_row()
            .flex_wrap()
            .child(cx.strut())
            .child(child_element),
        };
        next.style().justify_content = line_justify;
        next.style().align_items = Some(renderer::AlignItems::Baseline);
        next.style().inline = renderer::Inline::Lines;
        if doc.nodes[child].tag == "br" {
          place!(next, None);
        } else {
          line = Some(next);
        }
      } else if out_of_flow {
        // In place, out-of-flow boxes paint in tree order with the positioned boxes around them.
        if line.is_none() && columns.is_none() {
          el.push(child_element);
        } else {
          floating.push(child_element);
        }
      } else {
        if let Some(line) = line.take() {
          place!(line, None);
        }
        // An inline-block with a line of text in the font of the line is as tall as the strut above and
        // below its baseline, so it needs none.
        let covers = || {
          let own = &styles.values[child];
          let Some(built) = (match &child_element {
            renderer::Child::Node(node) => Some(node.style_ref()),
            renderer::Child::Kept(id) => build.tree.style_of(*id),
          }) else {
            return false;
          };
          let below = |length: renderer::Length| match length {
            renderer::Length::Px(value) => value.0 < 0.,
            renderer::Length::Calc(fraction, offset) => fraction < 0. || offset.0 < 0.,
            renderer::Length::Fraction(fraction) => fraction < 0.,
            renderer::Length::Auto | renderer::Length::Bound(_) => false,
          };
          own.display() == Some(Display::InlineBlock)
            && own
              .get(Prop::VERTICAL_ALIGN)
              .is_none_or(|value| value == "baseline")
            && own
              .overflow_x()
              .is_none_or(|value| value == Overflow::Visible)
            && own
              .overflow_y()
              .is_none_or(|value| value == Overflow::Visible)
            && own.get(Prop::CONTAIN).is_none_or(|value| value == "none")
            && own
              .get(Prop::CONTENT_VISIBILITY)
              .is_none_or(|value| value == "visible")
            && built.size.height == renderer::Length::Auto
            && built.max_size.height == renderer::Length::Auto
            && built.aspect_ratio.is_none()
            && !below(built.margin.top)
            && !below(built.margin.bottom)
            && own.get(Prop::FONT_FAMILY) == style.get(Prop::FONT_FAMILY)
            && styles.lengths[child].font.em == units.font.em
            && styles.lengths[child].font.lh == line_height
            && doc.nodes[child].children.iter().any(|&kid| {
              doc.nodes[kid].tag == "#text" && !doc.nodes[kid].text.trim_ascii().is_empty()
            })
        };
        let (child_element, aligned) = if (carry.strut_due
          || carry.struts
            && all_inline
            && joined != index + 1
            && !doc.nodes[child].tag.starts_with('#')
            && (display != Display::Inline || cx.percent_width(&child_element).is_none())
            && !covers())
          && doc.nodes[child].tag != "br"
        {
          carry.strut_due = false;
          let (first, rest, aligned) = cx.with_strut(child_element, line_justify);
          match rest {
            Some(element) => {
              place!(first, None);
              (element, aligned)
            }
            None => (first, aligned),
          }
        } else {
          (child_element, false)
        };
        let direct = columns.is_none();
        if display == Display::Inline && !doc.nodes[child].tag.starts_with('#') {
          lone = (lone.0 + 1, cx.percent_width(&child_element).flatten());
        }
        place!(child_element, Some(child));
        carry.strut_next = aligned && direct;
        if flow && all_inline && doc.nodes[child].tag == "br" {
          place!(line_break(), None);
        }
      }
    }
  }
  if let Some(anchor) = static_anchor.take() {
    match line.take() {
      Some(open) => line = Some(open.child(anchor)),
      None if all_inline => place!(anchor, None),
      None => line = Some(open_line(anchor, &mut line_strut)),
    }
  }
  match (line.take(), tail) {
    (Some(open), Some(tail)) => {
      let (first, rest, _) = cx.with_strut(tail.into(), line_justify);
      place!(open.child(first).children(rest), None);
    }
    (open, tail) => {
      if let Some(open) = open {
        place!(open, None);
      }
      if let Some(tail) = tail {
        place!(open_line(tail, &mut line_strut), None);
      }
    }
  }
  // An inline box around one box with a percent width must not stand between that box and the line.
  if let (1, Some(share)) = lone
    && hit.is_none()
  {
    spread(el.style(), share, line_justify);
    el.style().size.width =
      renderer::Length::Calc(1., px(padding[1] + padding[3] + borders[1] + borders[3]));
  }
  #[cfg(debug_assertions)]
  {
    culled_ids.sort_unstable();
    reader.plan.replace(culled_ids.into());
  }
  if let Some(columns) = columns {
    // A `column-span: all` child splits the columns into sets above and below it.
    let spanner = |child: &Option<usize>| {
      child.is_some_and(|child| styles.values[child].get(Prop::COLUMN_SPAN) == Some("all"))
    };
    let alone = !collected.iter().any(|(child, _)| spanner(child));
    let mut set = Vec::new();
    for (child, item) in collected {
      if !spanner(&child) {
        set.push(item);
        continue;
      }
      if !set.is_empty() {
        let items = std::mem::take(&mut set);
        el = el.child(column_set(style, content, columns, alone, items));
      }
      el = el.child(item);
    }
    if !set.is_empty() {
      el = el.child(column_set(style, content, columns, alone, set));
    }
  }
  el = el.children(floating);
  el
}
