use super::super::columns::{column_set, columns};
use super::super::query::static_mark;
use super::super::{Build, element};
use super::create;
use super::cx::{Carry, Cx, Frame};
use crate::css::properties::{Display, Position, Prop};
use crate::render::paint::text::{AtomSlot, InlineText, MarkBox};
use renderer::{px, relative};
use std::rc::Rc;

/// Lays out the inline content of a box as one paragraph, with its floats, atoms and out-of-flow boxes.
pub(super) fn paragraph(
  cx: &Cx<'_>,
  fr: &Frame,
  mut el: renderer::Node,
  carry: &mut Carry,
  data: Rc<crate::render::inline::InlineText>,
  content: Option<renderer::AlignContent>,
) -> renderer::Node {
  let Cx {
    reader,
    build,
    id,
    style,
    units,
    parsed,
    display,
    position,
    container,
    flow,
    multicol,
    flat,
    line_justify,
    rtl,
    ref hit,
    stacking,
    ..
  } = *cx;
  let Build {
    doc,
    styles,
    top_layer,
    view,
    flex_parent,
    ..
  } = *reader;
  let Carry {
    after,
    pseudo_atoms,
    ..
  } = carry;
  let padding = fr.padding;
  let content_box = || fr.content_box(cx);
  let made = parsed.made;
  #[cfg(debug_assertions)]
  reader.extra.set(super::super::kept::hashed(&*data.text));
  let atom_containing = content_box();
  let mut atom_elements: Vec<renderer::Child> = data
    .atoms
    .iter()
    .map(|atom| match atom.pseudo {
      0 => element(build, atom.node, atom_containing, container),
      pseudo => pseudo_atoms[usize::from(pseudo - 1)]
        .take()
        .unwrap_or_default()
        .into(),
    })
    .collect();
  let atom_slots: Rc<[AtomSlot]> = data
    .atoms
    .iter()
    .zip(&mut atom_elements)
    .map(|(atom, child)| cx.atom_slot(atom, child))
    .collect();
  let marks: Rc<[_]> = data.marks.iter().map(|_| Default::default()).collect();
  let text_box = style.get(Prop::TEXT_BOX).unwrap_or("");
  let trim = style.get(Prop::TEXT_BOX_TRIM).unwrap_or(text_box);
  let edge = style.get(Prop::TEXT_BOX_EDGE).unwrap_or(text_box);
  let (over, under) = (
    trim.contains("trim-both") || trim.contains("trim-start"),
    trim.contains("trim-both") || trim.contains("trim-end"),
  );
  let (mut trim_top, mut trim_bottom) = (0., 0.);
  if over || under {
    let system = build.text;
    let font = system.face(&parsed.face);
    let (size, height) = (px(units.font.em), px(units.font.lh));
    let baseline = f32::from(system.baseline(font, size, height, build.pixel_ratio));
    let [ascent, descent, _] = system.line_metrics(font, size).map(f32::from);
    if over {
      trim_top = baseline
        - if edge.contains("cap") {
          units.font.cap
        } else if edge.contains("ex") {
          units.font.ex
        } else {
          ascent
        };
    }
    if under {
      trim_bottom = units.font.lh
        - baseline
        - if edge.contains("alphabetic") {
          0.
        } else {
          descent
        };
    }
  }
  // The floats of the paragraph come first, so layout places them before its lines. Out-of-flow boxes
  // that the text leaves out come after it.
  for &(node, _) in &data.floats {
    el = el.child(float_box(cx, node, content_box()));
  }
  let mut placed = Vec::new();
  for &child in flat {
    if doc.nodes[child].parent == Some(id)
      && styles.values[child].display() != Some(Display::None)
      && crate::render::inline::placed_out_of_flow(&styles.values[child])
      && !top_layer.contains(&child)
    {
      placed.push(child);
    }
  }
  if data.greedy && hit.is_none() {
    el.text_style().set_text_wrap(renderer::TextWrap::Wrap);
  }
  let (justify, last) = crate::style::row_aligns(style, rtl);
  let plaintext = last.is_none()
    && style
      .get(Prop::TEXT_ALIGN)
      .is_none_or(|value| value == "start")
    && crate::style::plaintext(doc, styles, id);
  let mut paragraph = renderer::Node::from(InlineText {
    data: data.clone(),
    mixed: data.mixed(build.text),
    columned: build.columned || multicol,
    atoms: atom_slots.clone(),
    marks: marks.clone(),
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
  let alone = el.kids().is_empty()
    && placed.is_empty()
    && data.lifted.is_empty()
    && data.atoms.is_empty()
    && trim_top == 0.
    && trim_bottom == 0.
    && after.is_empty()
    && !stacking
    // A cell aligns its lines in its row.
    && !(reader.grid_parent && crate::style::role(styles, id) == crate::style::CELL)
    && (flex_parent || display != Display::Inline)
    && !rtl
    && line_justify.is_none()
    && content.is_none()
    && matches!(position, Position::Static | Position::Relative)
    && el.style_ref().overflow.x == renderer::Overflow::Visible
    && el.style_ref().overflow.y == renderer::Overflow::Visible
    && crate::render::effects::TRANSFORM_PROPS
      .iter()
      .all(|&prop| style.get(prop).is_none_or(|value| value == "none"))
    && style
      .get(Prop::WRITING_MODE)
      .is_none_or(|mode| mode.starts_with("horizontal"));
  if !alone {
    paragraph = paragraph.id(("text", data.key));
  }
  paragraph.style().flow = renderer::Flow::BLOCK;
  paragraph.style().float_offsets = data.float_offsets();
  if last.is_some() || justify[1] || plaintext {
    paragraph.style().flex_grow = 1.;
  }
  // Lines with percent atoms are as wide as the block, since their max-content counts the percentages as `auto`.
  if atom_slots.iter().any(|slot| slot.percent) {
    paragraph = paragraph.w(relative(1.));
  }
  // Text straight in a multi-column box breaks between its rows.
  let multicol = flow
    .then(|| {
      let content = content_box();
      columns(
        style,
        &units,
        content[0],
        [build.sized_area, build.sized_parent],
      )
      .filter(|_| multicol)
      .map(|set| (set, content))
    })
    .flatten();
  paragraph = cx.add_atoms(paragraph, &data, atom_elements);
  el = if let Some((set, content)) = multicol {
    let paragraph = paragraph.min_w(px(0.)).flex_shrink(1.);
    el.child(column_set(style, content, set, true, [paragraph]))
  } else if alone {
    el.adopt(paragraph)
  } else {
    el.child(
      paragraph
        .min_w(px(0.))
        .max_w(relative(1.))
        .flex_shrink(1.)
        .mt(px(-trim_top))
        .mb(px(-trim_bottom)),
    )
  };
  for child in placed {
    // The containing block of a positioned child is the padding box.
    let content = content_box();
    let containing = match styles.values[child].position() {
      Some(Position::Fixed) if !made.fixed => content,
      Some(Position::Absolute) if !made.absolute => content,
      _ => [
        content[0] + padding[1] + padding[3],
        content[1] + padding[0] + padding[2],
      ],
    };
    el = el.child(element(build, child, containing, container));
  }
  for child in beside(cx, fr, &data, &marks, padding) {
    el = el.child(child);
  }
  el
}

/// The marks of the static places in a text, and its out-of-flow boxes, which lay out beside it. `padding` is around
/// the text in the box that holds them.
pub(super) fn beside(
  cx: &Cx<'_>,
  fr: &Frame,
  data: &crate::render::inline::InlineText,
  marks: &Rc<[std::cell::Cell<crate::render::paint::text::MarkPlace>]>,
  padding: [f32; 4],
) -> Vec<renderer::Child> {
  let Cx {
    build,
    id,
    container,
    rtl,
    ..
  } = *cx;
  let Build {
    styles, top_layer, ..
  } = *build;
  let made = cx.parsed.made;
  let mut children: Vec<renderer::Child> = Vec::new();
  for (index, mark) in data.marks.iter().enumerate() {
    let at = match rtl && mark.block {
      true => renderer::node().right(px(padding[1])),
      false => renderer::node().left(px(padding[3])),
    };
    children.push(
      at.absolute()
        .top(px(padding[0]))
        .hooks(MarkBox {
          marks: marks.clone(),
          index,
          key: mark.key,
          block: mark.block,
        })
        .child(static_mark(mark.key, 0., true))
        .into(),
    );
  }
  // Out-of-flow boxes inside the inline boxes of the text, and at their static place: they lay out beside it,
  // with the inline boxes around them as ancestors.
  for &(node, pseudo) in &data.lifted {
    if top_layer.contains(&node) {
      continue;
    }
    let lifted = lifted(build, id, node);
    let (content, padding) = (fr.content_box(cx), fr.padding);
    let padded = [
      content[0] + padding[1] + padding[3],
      content[1] + padding[0] + padding[2],
    ];
    let contains = match (pseudo, styles.values[node].position()) {
      (0, Some(Position::Fixed)) => made.fixed,
      _ => made.absolute,
    };
    let containing = if contains { padded } else { content };
    children.push(match pseudo {
      0 => element(&lifted, node, containing, container),
      pseudo => create(
        &lifted,
        node,
        containing,
        container,
        Some(usize::from(pseudo - 1)),
      ),
    });
  }
  children
}

pub(super) fn float_box(cx: &Cx<'_>, node: usize, containing: [f32; 2]) -> renderer::Child {
  if cx.build.doc.nodes[node].parent == Some(cx.id) {
    element(cx.build, node, containing, cx.container)
  } else {
    element(
      &lifted(cx.build, cx.id, node),
      node,
      containing,
      cx.container,
    )
  }
}

fn lifted<'a>(build: &Build<'a>, id: usize, node: usize) -> Build<'a> {
  let path: Vec<usize> = std::iter::successors(build.doc.nodes[node].parent, |&up| {
    build.doc.nodes[up].parent
  })
  .take_while(|&up| up != id)
  .collect();
  Build {
    ancestors: (path.into_iter().rev()).fold(build.ancestors.clone(), |path, up| path.push(up)),
    flex_parent: false,
    grid_parent: false,
    perspective: None,
    zone: None,
    #[cfg(debug_assertions)]
    extra: Default::default(),
    #[cfg(debug_assertions)]
    plan: Default::default(),
    ..*build
  }
}
