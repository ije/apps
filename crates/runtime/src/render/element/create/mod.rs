mod align;
mod children;
mod controls;
mod cx;
mod finish;
pub(super) mod grid;
mod marker;
mod native;
mod outline;
mod paragraph;
mod props;
mod pseudos;
mod replaced;
mod svg;
mod turn;

use self::align::vertical_align;
use self::children::children;
use self::controls::controls;
use self::cx::{Carry, Cx, Frame, above, viewport};
use self::finish::finish;
use self::marker::list_marker;
use self::native::{control_layer, native_control};
use self::outline::outline;
use self::paragraph::paragraph;
use self::props::natural_box;
use self::props::{new_box, props};
use self::pseudos::pseudo_elements;
use self::replaced::{natural_measure, replaced};
use self::svg::svg_box;
use self::turn::{turn, turn_corners, turn_style};
use super::border::{bands, border_canvas, inset_shadows, shade_border};
use super::columns::columns;
use super::kept::{Query, Read, hashed};
use super::margin::{definite_line, in_flow, overscroll, viewport_overflow};
use super::query::{
  backdrop, box_parent, content_editable, padding_start, positioner, row_fill, scrolled,
  starts_line,
};
use super::{Build, element};
use crate::css;
use crate::css::properties::{Display, Overflow, Position, Prop};
use crate::render::layout::size::{
  broken_image, field_size, legend, natural_size, text_field, turn_sides,
};
use crate::render::{
  layout::cull,
  paint::{background::css_background, scrollbar},
};
use crate::style::{self};
use renderer::{Child, Rect, point, px, relative, size};
use std::{cell::RefCell, ops::ControlFlow, rc::Rc};

/// Builds the box of `id`, or with `pseudo` only that block pseudo-element of a spliced inline box.
pub(super) fn create(
  build: &Build<'_>,
  id: usize,
  containing: [f32; 2],
  container: [f32; 2],
  pseudo: Option<usize>,
) -> Child {
  renderer::count!(Creates);
  let reader = build;
  let Build {
    doc,
    styles,
    text,
    pixel_ratio,
    view,
    ref ancestors,
    flex_parent,
    grid_parent,
    measured,
    perspective: ref parent_perspective,
    siblings: _,
    ids: _,
    info,
    ref zone,
    columned,
    space,
    top_layer,
    reads,
    ..
  } = *build;
  let depth = ancestors.len();
  let mark = reads.borrow().len();
  let node = &doc.nodes[id];
  let style = &styles.values[id];
  let extras = styles.extras(id);
  let display = style
    .display()
    .unwrap_or(if node.tag.starts_with('#') && node.tag != "#text" {
      Display::Block
    } else {
      Display::Inline
    });
  // Like Chrome, an inline broken image with alt text ignores its size, also when only the UA sheet made it
  // an inline block.
  let broken = broken_image(node);
  let alt = broken
    .then(|| node.attrs.get("alt").filter(|alt| !alt.is_empty()))
    .flatten();
  let sizeless = alt.is_some()
    && (display == Display::Inline
      || display == Display::InlineBlock && styles.flags[id] & style::AGENT_DISPLAY != 0);
  let display = if sizeless {
    Display::InlineBlock
  } else if display == Display::Inline && crate::render::inline::holds_block_box(doc, styles, id) {
    Display::Block
  } else {
    display
  };
  let mut units = styles.lengths[id];
  units.container = Some(container);
  let parsed = view.plans.borrow_mut().get(style, &units, pixel_ratio);
  let order = parsed.order;
  let parent = box_parent(doc, styles, id);
  let parent_display = parent.and_then(|parent| styles.values[parent].display());
  let positioned = style
    .position()
    .is_some_and(|value| value != Position::Static);
  let layered =
    order.is_some() && (positioned || flex_parent || parent_display.is_some_and(Display::is_grid));
  // Keep one stacking context and layer throughout opacity animations so frames only patch opacity.
  let composited = info[id].flags & cull::COMPOSITED != 0;
  let made = parsed.made;
  // A box in a 3D rendering context draws in a plane of its own.
  let joins = space
    && display != Display::Inline
    && (made.transformed
      || made.preserves
      || parent_perspective.is_some()
      || style.get(Prop::BACKFACE_VISIBILITY) == Some("hidden"));
  // Every layer needs a stacking context so z-indexed descendants cannot escape its transform, opacity or
  // clip.
  let stacking = id == 0 || composited || made.stacking || layered || joins;
  let chain = ancestors.push(id);
  // A column width can give columns for a wider content box than the containing one, so it always counts here.
  let multicol = columns(style, &units, containing[0], [false; 2]).is_some()
    || style
      .get(Prop::COLUMN_WIDTH)
      .is_some_and(|value| value != "auto");
  let plain = display.is_grid()
    && (style::role(styles, id) == 0 || style::table_box(style::role(styles, id)));
  let sized = props::sized_width(&node.tag, style)
    && crate::render::layout::size::turned(doc, styles, id).is_none();
  let child_build = Build {
    columned: columned || multicol,
    space: made.preserves,
    #[cfg(debug_assertions)]
    extra: Default::default(),
    #[cfg(debug_assertions)]
    plan: Default::default(),
    // Columns move boxes away from their flow, and a spacer for a box could not break between columns.
    zone: zone
      .as_ref()
      .filter(|_| info[id].flags & cull::MOVES_CONTENT == 0)
      .filter(|_| {
        info[id].flags & cull::CHANGED == 0 || matches!(display, Display::Block | Display::FlowRoot)
      })
      .filter(|_| !multicol)
      // The contents of a box that skips them at times keep no spacers: their records could outlive a skip.
      .filter(|_| {
        info[id].flags & cull::SKIPS == 0
          || style
            .get(Prop::CONTENT_VISIBILITY)
            .is_none_or(|value| value == "visible")
      })
      .and_then(|zone| {
        let reshaped = zone.reshaped || info[id].flags & cull::CHANGED != 0;
        if style
          .overflow_y()
          .is_none_or(|value| value == Overflow::Visible)
        {
          return Some(if reshaped == zone.reshaped {
            zone.clone()
          } else {
            Rc::new(cull::Zone {
              reshaped,
              ..(**zone).clone()
            })
          });
        }
        let store = view.store.borrow();
        let dom = store.page_state(view.id)?;
        let rect = *dom.geometry.mirror.get(&id)?;
        let moved = dom.layout.cull.scrolled.get(&id).copied().unwrap_or(0.);
        Some(Rc::new(cull::Zone {
          reshaped,
          top: zone.top.max(rect[1]) + moved,
          bottom: zone.bottom.min(rect[1] + rect[3]) + moved,
          clips: zone.clips.iter().copied().chain([id]).collect(),
          resized: zone.resized,
          since: zone.since,
        }))
      }),
    ancestors: chain.clone(),
    flex_parent: display.is_flex(),
    grid_parent: plain,
    // Layout gives a content keyword width, so the boxes in it take their percent edges from layout too.
    area: reader.area || reader.grid_parent || sized,
    sized_parent: sized,
    sized_area: (reader.sized_area || sized) && !plain,
    perspective: style
      .get(Prop::PERSPECTIVE)
      .filter(|value| *value != "none")
      .and_then(|value| styles.lengths[id].resolve(value, 0.))
      .map(|distance| {
        (
          distance,
          style
            .get(Prop::PERSPECTIVE_ORIGIN)
            .map(str::to_owned)
            .unwrap_or_else(|| "50% 50%".into()),
        )
      }),
    ..*reader
  };
  let build = &child_build;
  let position = style.position().unwrap_or(Position::Static);
  let positioner = positioner(position, ancestors.iter(), |ancestor| {
    crate::render::effects::establishes(&styles.values[ancestor])
  });
  if position.is_absolute() {
    let scope = positioner
      .and_then(|block| ancestors.place(block))
      .map_or(1, |index| index + 1);
    reader.log(
      Query::Positioner(position == Position::Fixed),
      scope,
      hashed(positioner),
    );
  }
  if position.is_absolute() || order.is_some() && !positioned && !flex_parent {
    reader.log(Query::FlatParent, depth, hashed((parent, parent_display)));
  }
  let positioner = positioner.filter(|_| id != 0);
  // An inline box can be a part of the text of its block, so its out-of-flow boxes follow the containing block it
  // gives them even when it is their parent. When it has a box of its own, that is the same place.
  let parent_box = parent.filter(|&parent| {
    !position.is_absolute()
      || doc.nodes[parent].tag.starts_with('#')
      || parent_display.is_some_and(|display| display != Display::Inline)
  });
  let viewport = || viewport(reader);
  let block_size = if position == Position::Fixed && positioner.is_none() {
    Some(viewport())
  } else {
    positioner
      .filter(|&block| Some(block) != parent_box)
      .and_then(|block| {
        if block == 0 {
          return Some(viewport());
        }
        // Prefer the last layout to the estimate: missed min/max constraints can cause endless
        // redraws.
        let size = reader.block_size(view.store.borrow().page_state(view.id), block);
        reader.log(
          Query::Block(block as u32),
          0,
          hashed(size.map(|size| size.map(f32::to_bits))),
        );
        size
      })
  };
  let containing = block_size.unwrap_or(containing);
  // Element building and layout recurse per level, so deep pages must not overflow the stack.
  if chain.len() > 256 || style.display() == Some(Display::None) {
    return renderer::node().hidden().into();
  }
  let opacity = parsed.opacity;
  // Use element opacity at zero. A hidden layer still costs two render passes.
  // A leaf fades each of its paints alone, which is right only when they don't overlap. Paints outside the border
  // box (outer shadows, an outline) can overlap only each other, and paints inside it only each other.
  let overlapping = || {
    let shadows = |inset| {
      style.get(Prop::BOX_SHADOW).map_or(0, |value| {
        (css::value::box_shadows(&units, value, inset).iter())
          .filter(|shadow| !shadow.color.is_transparent())
          .count()
      })
    };
    let images = style
      .get(Prop::BACKGROUND_IMAGE)
      .filter(|value| *value != "none")
      .map_or(0, |value| css::value::tokens::components(value, ',').len());
    let border = (units.borders(style, 0.).into_iter())
      .zip(parsed.border_colors)
      .any(|(width, color)| width > 0. && color.a > 0.);
    let outline = style.get(Prop::OUTLINE_STYLE).and_then(|kind| {
      let offset = style
        .get(Prop::OUTLINE_OFFSET)
        .and_then(|v| units.resolve(v, containing[0]))
        .unwrap_or(0.);
      match kind {
        "none" | "hidden" => None,
        // A focus ring moves 1px into a border.
        "auto" => Some(offset < 0. || offset < 1. && border),
        _ => Some(offset < 0.),
      }
    });
    let content = cull::replaced(&node.tag)
      || matches!(
        node.tag.as_str(),
        "img" | "input" | "textarea" | "select" | "progress" | "meter" | "terminal"
      )
      || styles.generated(id).is_some_and(|pseudos| {
        pseudos.iter().any(|pseudo| {
          pseudo
            .get(Prop::CONTENT)
            .is_some_and(|value| !matches!(value, "none" | "normal"))
            && pseudo.display() != Some(Display::None)
        })
      });
    let inside = shadows(true)
      + images
      + [
        parsed.background.is_some(),
        border,
        content,
        outline == Some(true),
      ]
      .into_iter()
      .filter(|&paints| paints)
      .count();
    inside > 1 || shadows(false) + usize::from(outline == Some(false)) > 1
  };
  let effect_layer = (made.layer
    || opacity > 0. && opacity < 1. && (!node.children.is_empty() || overlapping())
    || composited)
    .then_some(opacity);
  let selection_colors = match extras.selection.as_ref() {
    Some(selection) => style::selection_colors(style, Some(selection)),
    None => parsed.selection,
  };
  let face = &parsed.face;
  let line_height = parsed.line_height;
  let mut carry = Carry::default();
  if node.tag == "br" && !measured.borrow().joined.contains_key(&id) {
    let empty = starts_line(build, id);
    reader.log(Query::Break, depth, hashed(empty));
    let painter = view.clone();
    let look = crate::render::paint::text::CaretLook::new(style);
    let (font, em) = (text.face(face), px(units.font.em));
    let font = (
      font,
      em,
      text.baseline(font, em, px(line_height), pixel_ratio),
    );
    let view = view.clone();
    let above = above(reader, &units, &parsed);
    // Like Chromium, the box of a `<br>` is the content area of its font, not the line.
    let [ascent, descent, _] = text
      .line_metrics(text.face(face), px(units.font.em * pixel_ratio))
      .map(|value| f32::from(value) / pixel_ratio);
    let mut br = renderer::canvas(
      move |bounds, _| {
        let view = &*view;
        view
          .store
          .borrow_mut()
          .state(view.id)
          .geometry
          .mirror
          .insert(
            id,
            [
              f32::from(bounds.left()),
              f32::from(bounds.top()) + above - ascent,
              0.,
              ascent + descent,
            ],
          );
      },
      move |bounds, _, window| {
        let caret = painter.store.try_borrow().is_ok_and(|store| {
          store
            .page_state(painter.id)
            .is_some_and(|dom| dom.interaction.selection_caret == Some(id))
        });
        if caret {
          window.paint_volatile();
          crate::render::paint::text::paint_caret(
            &painter,
            [id, 0, 0],
            bounds.origin,
            px(line_height),
            None,
            font,
            look,
            window,
          );
        }
      },
    )
    .h(px(above))
    .mb(px(line_height - above))
    .flex_shrink_0()
    .baseline(renderer::Baseline::Bottom);
    br = if empty { br.w_full() } else { br.w(px(0.)) };
    return br.into();
  }
  let flow = !(display.is_flex() || display.is_grid());
  // A box that skips its contents sizes as if empty, or as its `contain-intrinsic-size`. For a script that reads
  // the geometry of the contents, it builds them but keeps the size it had without them.
  let (skipped, forced, intrinsic, last) = if info[id].flags & cull::SKIPS != 0 {
    let last = view
      .store
      .borrow()
      .page_state(view.id)
      .and_then(|dom| dom.layout.cull.widths.get(&id).copied());
    let mut measured = measured.borrow_mut();
    let skips = cull::skips(info[id].flags, style, id, &measured, false);
    let forced = skips && measured.forced.contains(&id);
    // A box remembers the last size it had with its contents.
    let remembered = measured.remembered.entry(id).or_insert((None, true));
    let was = remembered.1;
    if skips && !was {
      remembered.0 = last.or(remembered.0);
    }
    remembered.1 = skips;
    let remembered = remembered.0;
    (
      skips && !forced,
      forced,
      skips.then(|| crate::render::layout::size::intrinsic_size(style, &units, remembered)),
      // The last size is the size without the contents only if the last build skipped them.
      last.filter(|_| was),
    )
  } else {
    (false, false, None, None)
  };
  let mut flat = Vec::new();
  let drawable = style::drawable_canvas(node, style);
  let mut pending: Vec<usize> = if skipped {
    Vec::new()
  } else if drawable {
    let boxes = |child: &&usize| !doc.nodes[**child].tag.starts_with('#');
    node.children.iter().rev().filter(boxes).copied().collect()
  } else if matches!(
    node.tag.as_str(),
    "svg"
      | "canvas"
      | "iframe"
      | "progress"
      | "meter"
      | "terminal"
      | "input"
      | "img"
      | "video"
      | "audio"
  ) {
    Vec::new()
  } else {
    node.children.iter().rev().copied().collect()
  };
  // Spliced inline boxes, with the range of their content in `flat`. The end of a box is `!index` in `pending`.
  let mut cuts: Vec<(usize, usize, usize)> = Vec::new();
  // The parts of the spliced boxes: their place in `flat`, and the key of their text or their first and last block.
  let mut cut_parts: Vec<(usize, usize, crate::render::paint::Piece)> = Vec::new();
  // The block `::before` and `::after` of spliced boxes: their place in `flat` and their index.
  let mut cut_pseudos: Vec<(usize, usize)> = Vec::new();
  while let Some(child) = pending.pop() {
    if child > usize::MAX / 2 {
      let cut = cuts[!child].0;
      if crate::render::inline::pseudo_blocks(styles, cut).is_some_and(|[_, after]| after) {
        cut_pseudos.push((flat.len(), 1));
        flat.push(cut);
      }
      cuts[!child].2 = flat.len();
    // A plain block is an element with a box, and its flags are closer than its node.
    } else if info[child].flags & cull::PLAIN_BLOCK != 0 {
      flat.push(child);
    } else if styles.values[child].display() == Some(Display::Contents) {
      pending.extend(doc.nodes[child].children.iter().rev());
    } else if flow && !drawable && crate::render::inline::holds_block_box(doc, styles, child) && {
      let spliced = crate::render::inline::spliced(doc, styles, child);
      reader.log(Query::Spliced(child as u32), depth, hashed(spliced));
      spliced
    } {
      pending.push(!cuts.len());
      cuts.push((child, flat.len(), flat.len()));
      pending.extend(doc.nodes[child].children.iter().rev());
      if crate::render::inline::pseudo_blocks(styles, child).is_some_and(|[before, _]| before) {
        cut_pseudos.push((flat.len(), 0));
        flat.push(child);
      }
    } else if !matches!(doc.nodes[child].tag.as_str(), "#comment" | "#doctype")
      && !(doc.nodes[child].tag == "br" && styles.values[child].display() == Some(Display::None))
      && !(doc.nodes[child].tag == "#text"
        && (matches!(node.tag.as_str(), "select" | "optgroup")
                    // A closed <details> shows only its summary.
                    || node.tag == "details" && !node.attrs.contains_key("open")))
    {
      flat.push(child);
    }
  }
  if display.is_flex() || display.is_grid() {
    measured.borrow_mut().note_runs(doc, styles, &flat);
  }
  let cut_ids: rustc_hash::FxHashSet<usize> = cuts.iter().map(|&(cut, ..)| cut).collect();
  let rtl = super::query::rtl(doc, styles, id);
  let line_justify = match (style.get(Prop::TEXT_ALIGN), rtl) {
    (Some("right" | "-webkit-right"), _)
    | (Some("end"), false)
    | (None | Some("start" | "justify"), true) => Some(renderer::AlignContent::End),
    (Some("center" | "-webkit-center"), _) => Some(renderer::AlignContent::Center),
    _ => None,
  };
  let mut cx = Cx {
    reader,
    build,
    id,
    node,
    style,
    units,
    parsed: &parsed,
    display,
    position,
    containing,
    container,
    pseudo,
    depth,
    multicol,
    flow,
    flat: &flat,
    cuts: &cuts,
    cut_ids: &cut_ids,
    cut_pseudos: &cut_pseudos,
    flexbox: display.is_flex(),
    editable: text_field(node, style),
    stacking,
    composited,
    drawable,
    layered,
    mark,
    order,
    positioned,
    joins,
    parent_box,
    positioner,
    share: None,
    parent,
    block_size,
    opacity,
    effect_layer,
    selection_colors,
    broken,
    alt,
    sizeless,
    first_content: None,
    last_content: None,
    run_texts: RefCell::default(),
    layers: RefCell::default(),
    rtl,
    line_justify,
    all_inline: false,
    hit: None,
  };
  cx.first_content = flat.iter().position(|&child| cx.content(child));
  cx.last_content = flat.iter().rposition(|&child| cx.content(child));
  let breaks = display != Display::Inline
    && flat.iter().any(|&child| doc.nodes[child].tag == "br")
    && cx.inline_text().is_none();
  // A multi-column box puts its lines into the columns, so its children never make the lines of the box itself.
  let all_inline = flow
    && !multicol
    && !flat.is_empty()
    && !breaks
    && flat.iter().all(|&child| {
      cx.inline_level(child) || styles.values[child].display() == Some(Display::None)
    })
    && cx.inline_text().is_none_or(|text| text.floats.is_empty());
  cx.all_inline = all_inline;
  // Use the in-flow image's ratio for auto height: Taffy drops a flex-row item's ratio with percentage
  // width.
  let (mut natural, mut natural_ratio) = match node.tag.as_str() {
    "img" | "video" => (None, None),
    _ => {
      natural_size(doc, id, None, style).map_or((None, None), |(size, ratio)| (Some(size), ratio))
    }
  };
  #[cfg(debug_assertions)]
  let checking = reader.checking;
  #[cfg(not(debug_assertions))]
  let checking = false;
  // Include every shared-style input in the key: plan, call, own reads and child facts.
  // A box whose children make no line, like spaces and hidden elements, has no baseline of its own.
  let share = (parsed.shareable
    && !checking
    && info[id].flags & cull::SKIPS == 0
    && parent_perspective.is_none()
    && natural.is_none()
    && id != 0
    && !broken
    && node.native_control(style).is_none()
    && extras.generated.is_none()
    && !top_layer.contains(&id)
    && crate::render::layout::size::turned(doc, styles, id).is_none()
    && matches!(
      node.tag.as_str(),
      "div"
        | "span"
        | "a"
        | "p"
        | "section"
        | "article"
        | "header"
        | "footer"
        | "nav"
        | "main"
        | "aside"
        | "h1"
        | "h2"
        | "h3"
        | "h4"
        | "h5"
        | "h6"
        | "b"
        | "i"
        | "strong"
        | "em"
        | "small"
        | "label"
        | "ul"
        | "ol"
        | "li"
        | "code"
        | "form"
    ))
  .then(|| {
    use std::hash::{Hash, Hasher};
    let texted = cx
      .inline_text()
      .map(|data| (data.text.is_empty(), data.greedy));
    let mut hasher = rustc_hash::FxHasher::default();
    (
      Rc::as_ptr(&parsed),
      containing.map(f32::to_bits),
      container.map(f32::to_bits),
      block_size.is_some(),
      (flex_parent, grid_parent, plain),
      columned,
      space,
      info[id].flags & !(cull::CHANGED | cull::CHILDREN_CHANGED | cull::GEOMETRY_CHANGED),
      (
        all_inline,
        node.children.is_empty(),
        texted,
        cx.blank(),
        cx.empty_inline(),
      ),
      // A box at the top of a shadow tree takes no floats from outside, so it gets no Flow::BLOCK.
      node
        .parent
        .is_none_or(|parent| doc.nodes[parent].tag.starts_with('#')),
    )
      .hash(&mut hasher);
    hasher.finish()
  });
  cx.share = share;
  cx.hit = share.and_then(|key| {
    let shared = view.shared.borrow();
    let store = view.store.borrow();
    let dom = store.page_state(view.id);
    let here = |read: &Read| Read {
      query: read.query.moved(u32::MAX, id as u32).unwrap_or(read.query),
      ..*read
    };
    let found = shared.get(&key)?.iter().rev().find(|entry| {
      Rc::ptr_eq(&entry.plan, &parsed)
        && entry
          .reads
          .iter()
          .all(|read| reader.replay(id, containing, dom, &here(read)))
    })?;
    reads
      .borrow_mut()
      .extend(found.reads.iter().map(|read| Read {
        scope: if read.scope == 0 {
          0
        } else {
          (depth + 2).saturating_sub(usize::from(read.scope)).max(1) as u16
        },
        reader: depth as u16,
        ..here(read)
      }));
    Some(found.style.clone())
  });
  let hit = &cx.hit;
  let mut el = match hit {
    Some(style) => renderer::shared(style.clone()).id(id),
    None => new_box(&cx),
  };
  if stacking {
    if hit.is_none() {
      el = el.stacking();
    }
    el = el.child(renderer::layers(true));
  }
  if all_inline || display == Display::Inline {
    if hit.is_none() {
      el = el.flex_row().flex_wrap();
      el.style().justify_content = line_justify;
      el.style().align_items = Some(renderer::AlignItems::Baseline);
      // A box that is stretched taller keeps its lines at the top, without space between them.
      el.style().align_content = Some(renderer::AlignContent::FlexStart);
      el.style().inline = renderer::Inline::Lines;
    }
    let merged = !text_field(node, style)
      && !matches!(node.tag.as_str(), "svg" | "canvas" | "iframe" | "terminal")
      && cx.inline_text().is_some();
    if !merged
      && flat.iter().any(|&child| {
        !doc.nodes[child].tag.starts_with('#')
          && doc.nodes[child].tag != "br"
          && styles.values[child].display() != Some(Display::Inline)
          && in_flow(doc, info, child)
          && !crate::render::inline::makes_no_line(doc, styles, child)
      })
    {
      (carry.strut_due, carry.struts) = (display != Display::Inline, true);
    }
  }
  // The content of replaced elements paints above the background layers, which are built later.
  let mut content_layers: Vec<Child> = Vec::new();
  let (mut grid_bar, mut picture) = (None, None);
  if broken
    || matches!(
      node.tag.as_str(),
      "canvas" | "terminal" | "img" | "video" | "::view-transition-old" | "::view-transition-new"
    )
  {
    el = replaced(
      &cx,
      el,
      &mut natural,
      &mut natural_ratio,
      &mut content_layers,
      &mut grid_bar,
      &mut picture,
    );
  }
  if let Some(size) = natural.as_mut().filter(|_| units.font.zoom != 1.) {
    *size = size.map(|side| side * units.font.zoom);
  }
  if node.tag == "svg" {
    el = svg_box(&cx, el, &mut content_layers);
  }
  let input = (node.tag == "input").then(|| node.input_type());
  let appkit = node.native_control(style);
  if appkit.is_some() {
    crate::render::paint::native::register(&view.controls, id);
  }
  let check = input.is_some_and(|kind| {
    kind.eq_ignore_ascii_case("checkbox") || kind.eq_ignore_ascii_case("radio")
  });
  let editable = cx.editable;
  let mut field_layer = None;
  if input.is_some() || appkit.is_some() || editable {
    (el, field_layer) = controls(&cx, el, input, appkit);
  }
  if hit.is_none()
    && let Some(ink) = style
      .get(Prop::WEBKIT_TEXT_FILL_COLOR)
      .and_then(css::value::color::paint)
      .or(parsed.ink)
  {
    el = el.text_color(ink);
  }
  let inline_box = display == Display::Inline
    && !node.tag.starts_with('#')
    && !flex_parent
    && !grid_parent
    && !matches!(
      node.tag.as_str(),
      "img" | "svg" | "canvas" | "input" | "button" | "select" | "textarea" | "iframe"
    )
    && !position.is_absolute();
  let mut inline_fill = renderer::Color::TRANSPARENT;
  let mut clipped_fill = None;
  // With `background-clip: text`, the background paints in one layer that shows through the text.
  let text_clip = !matches!(node.tag.as_str(), "html" | "body")
    && style
      .get(Prop::BACKGROUND_CLIP)
      .is_some_and(|value| value.contains("text"));
  let mut text_fill = None;
  // The root element paints the background of the canvas, also when it comes from the body.
  let source = matches!(node.tag.as_str(), "html" | "body")
    .then(|| crate::render::paint::background::canvas_source(doc, styles))
    .flatten();
  let propagated = node.tag == "body" && source == Some(id);
  let canvas = source.filter(|_| node.tag == "html" && node.parent == Some(0));
  let mut cell_background = parsed.background.filter(|_| !propagated);
  if cell_background.is_none() && style::role(styles, id) == style::CELL {
    cell_background = row_fill(doc, styles, id);
    let table = std::iter::successors(node.parent, |&parent| doc.nodes[parent].parent)
      .find(|&parent| !(style::ROW..=style::FOOTER).contains(&style::role(styles, parent)));
    reader.log(
      Query::RowFill,
      table.map_or(0, |table| reader.scope_of(id, table)),
      hashed(cell_background.map(|fill| fill.to_array().map(f32::to_bits))),
    );
  }
  if let Some(color) = cell_background {
    let blended = style
      .get(Prop::BACKGROUND_BLEND_MODE)
      .is_some_and(|value| value.split(',').any(|mode| mode.trim() != "normal"))
      && style
        .get(Prop::BACKGROUND_IMAGE)
        .is_some_and(|value| value != "none");
    // The color fills the clip box of the bottom layer.
    let clip = style.get(Prop::BACKGROUND_CLIP).unwrap_or("");
    let clip = if clip.contains(',') {
      let clips = css::value::tokens::components(clip, ',');
      let layers = style
        .get(Prop::BACKGROUND_IMAGE)
        .map_or(1, |value| css::value::tokens::components(value, ',').len());
      clips
        .get((layers.max(1) - 1) % clips.len().max(1))
        .map_or("", |clip| clip.trim())
    } else {
      clip.trim()
    };
    if blended {
    } else if text_clip {
      text_fill = Some(color);
    } else if inline_box {
      inline_fill = color;
    } else if matches!(clip, "padding-box" | "content-box") {
      clipped_fill = Some((color, 1 + u8::from(clip == "content-box")));
    } else if hit.is_none() {
      el = el.bg(color);
    }
  }
  let fallback = if node.tag == "textarea" {
    Overflow::Auto
  } else {
    Overflow::Visible
  };
  let overflow = style.overflow().map(|axis| axis.unwrap_or(fallback));
  let at_viewport = viewport_overflow(doc, styles, id);
  if node.tag == "body" {
    reader.log(Query::BodyOverflow, depth, hashed(at_viewport));
  }
  let overflow = match at_viewport {
    true => [Overflow::Visible; 2],
    false => overflow,
  };
  // `content-visibility` and `contain` contain the paint of the contents, like `overflow: clip`.
  let overflow = if !matches!(node.tag.as_str(), "html" | "body")
    && (info[id].flags & cull::SKIPS != 0
      && style
        .get(Prop::CONTENT_VISIBILITY)
        .is_some_and(|v| v != "visible")
      || hit.is_none()
        && !inline_box
        && style.get(Prop::CONTAIN).is_some_and(|value| {
          ["paint", "strict", "content"]
            .iter()
            .any(|kind| value.contains(kind))
        })) {
    overflow.map(|value| {
      if value == Overflow::Visible {
        Overflow::Clip
      } else {
        value
      }
    })
  } else {
    overflow
  };
  let boxed = overflow
    .iter()
    .any(|value| !matches!(*value, Overflow::Visible | Overflow::Clip));
  if hit.is_none()
    && !cull::replaced(&node.tag)
    && !matches!(
      node.tag.as_str(),
      "img"
        | "svg"
        | "audio"
        | "input"
        | "button"
        | "textarea"
        | "select"
        | "progress"
        | "meter"
        | "terminal"
    )
  {
    el.style().collapse = super::margin::collapse(
      style,
      display,
      !boxed
        && id != 0
        && !matches!(node.tag.as_str(), "html" | "fieldset")
        && style::role(styles, id) == 0
        && !position.is_absolute()
        && super::margin::float_side(style).is_none()
        && !flex_parent
        && !grid_parent,
    );
  }
  let overflow = overflow.map(|value| match value {
    Overflow::Auto | Overflow::Scroll => renderer::Overflow::Scroll,
    Overflow::Hidden => renderer::Overflow::Hidden,
    Overflow::Clip if boxed => renderer::Overflow::Hidden,
    Overflow::Clip => renderer::Overflow::Clip,
    _ if boxed => renderer::Overflow::Scroll,
    _ => renderer::Overflow::Visible,
  });
  if hit.is_none() && overflow != [renderer::Overflow::Visible; 2] && !editable {
    el.style().overflow.x = overflow[0];
    el.style().overflow.y = overflow[1];
    if overflow.contains(&renderer::Overflow::Clip)
      && let Some(value) = style.get(Prop::OVERFLOW_CLIP_MARGIN)
    {
      let margin = crate::render::effects::clip::margin(value, style, &units, containing[0]);
      el.style().clip_margin = margin.map(Box::new);
    }
  }
  let scrolls = overflow.map(|axis| axis == renderer::Overflow::Scroll);
  if overflow
    .iter()
    .any(|&axis| axis != renderer::Overflow::Visible)
  {
    let mut store = view.store.borrow_mut();
    let turned = &mut store.state(view.id).geometry.turned;
    if id != 0 && crate::render::layout::size::turned(doc, styles, id).is_some() {
      turned.insert(id);
    } else {
      turned.remove(&id);
    }
  }
  let gutter = overflow[1] == renderer::Overflow::Hidden
    && (style.get(Prop::SCROLLBAR_GUTTER)).is_some_and(|value| value.starts_with("stable"));
  let look = if scrolls.contains(&true) || gutter {
    let backdrop = backdrop(doc, styles, id);
    reader.log(
      Query::Backdrop(id as u32),
      backdrop.map_or(1, |(provider, _)| reader.scope_of(id, provider)),
      hashed(backdrop),
    );
    reader.log(Query::Theme, 0, hashed(crate::native::theme_state() & 1));
    scrollbar::Look::new(
      style,
      extras.scrollbars.as_deref(),
      &units,
      backdrop.map(|(_, ink)| ink),
    )
  } else {
    None
  };
  let reserved = look.as_ref().map_or([0.; 2], |look| {
    // Make the handle before the read, or the read logs none and its replay finds the handle.
    let mut store = view.store.borrow_mut();
    let dom = store.state(view.id);
    let handle = dom.geometry.scroll.entry(id).or_default();
    reader.log(Query::Scroll(id as u32), 0, hashed(scrolled(Some(handle))));
    look.space(look.shown(scrolls, handle))
  });
  let mut padding = parsed.padding.unwrap_or_else(|| {
    units
      .edges(style, css::properties::PADDING, containing[0])
      .map(|value| value.max(0.))
  });
  padding[1] += reserved[1];
  padding[2] += reserved[0];
  let opposite = if style
    .get(Prop::SCROLLBAR_GUTTER)
    .is_some_and(|value| value.contains("both-edges"))
  {
    reserved[1]
  } else {
    0.
  };
  padding[3] += opposite;
  if hit.is_none() {
    el = el
      .pt(px(padding[0]))
      .pr(px(padding[1]))
      .pb(px(padding[2]))
      .pl(px(padding[3]));
    el.style().bars = renderer::Edges {
      top: px(0.),
      right: px(reserved[1]),
      bottom: px(reserved[0]),
      left: px(opposite),
    };
  }
  let mut margin = units.edges(style, css::properties::MARGIN, containing[0]);
  if hit.is_none() {
    el = el
      .mt(px(margin[0]))
      .mr(px(margin[1]))
      .mb(px(margin[2]))
      .ml(px(margin[3]));
  }
  if node.tag == "legend"
    && let Some(fieldset) = node.parent
    && doc.nodes[fieldset].tag == "fieldset"
    && let Some((legend, _, top, _)) = legend(doc, styles, fieldset)
    && legend == id
  {
    let (start, rtl) = padding_start(styles, fieldset, containing[0]);
    reader.log(
      Query::FlatParentPadding,
      depth,
      hashed(Some((start.to_bits(), rtl))),
    );
    el = el.absolute().top(px(top - margin[0]));
    el = match rtl {
      true => el.right(px(start)),
      false => el.left(px(start)),
    };
  }
  if hit.is_none() && info[id].flags & cull::PLAIN_BLOCK != 0 && style::role(styles, id) == 0 {
    el.style().spaced = true;
  }
  for (side, prop) in css::properties::MARGIN.iter().enumerate() {
    if hit.is_none() && style.get(*prop).is_some_and(|s| s == "auto") {
      el = match side {
        0 => el.mt_auto(),
        1 => el.mr_auto(),
        2 => el.mb_auto(),
        _ => el.ml_auto(),
      };
    }
  }
  if hit.is_none()
    && (grid_parent
      || reader.area
        && (!flex_parent || reader.sized_area)
        && cull::relative_edges(style)
        && cull::plain_tag(&node.tag)
        && styles.generated(id).is_none())
  {
    grid::area_edges(
      &units,
      style,
      el.style(),
      [0., reserved[1], reserved[0], opposite],
      grid_parent,
    );
    // Warning: the build can't add the percent padding that layout resolves to a size of the content box.
    let own = el.style();
    own.content_box = style::role(styles, id) != style::CELL
      && style.get(Prop::BOX_SIZING) != Some("border-box")
      && !sized
      && [
        Prop::WIDTH,
        Prop::MIN_WIDTH,
        Prop::MAX_WIDTH,
        Prop::HEIGHT,
        Prop::MIN_HEIGHT,
        Prop::MAX_HEIGHT,
      ]
      .into_iter()
      .any(|prop| {
        style
          .get(prop)
          .is_some_and(|value| !matches!(value, "auto" | "none"))
      })
      && [
        own.padding.top,
        own.padding.right,
        own.padding.bottom,
        own.padding.left,
      ]
      .iter()
      .any(|side| matches!(side, renderer::Length::Calc(..)));
  }
  if hit.is_none() && !grid_parent && !flex_parent && !position.is_absolute() {
    grid::block_margins(&units, style, el.style());
  }
  let rtl_parent = !grid_parent && reader.parent(id, Prop::DIRECTION) == Some("rtl");
  if rtl_parent && hit.is_none() {
    el.style().flow |= renderer::Flow::RTL;
  }
  if hit.is_none() && rtl {
    el.style().flow |= renderer::Flow::RTL_BLOCK;
  }
  let blockish = !flex_parent
    && !grid_parent
    && style.display().is_some_and(|value| {
      matches!(
        value,
        Display::Block
          | Display::ListItem
          | Display::Table
          | Display::Flex
          | Display::Grid
          | Display::FlowRoot
      )
    })
    && style.get(Prop::FLOAT).is_none_or(|value| value == "none")
    && !position.is_absolute()
    && (style.get(Prop::WIDTH).is_some_and(|value| value != "auto") || natural.is_some())
    && [Prop::MARGIN_LEFT, Prop::MARGIN_RIGHT]
      .into_iter()
      .all(|prop| style.get(prop).is_none_or(|value| value != "auto"));
  // Like Chrome, the `-webkit-` text alignments also align the blocks inside.
  let side = blockish
    .then(|| reader.parent(id, Prop::TEXT_ALIGN))
    .flatten()
    .and_then(|value| value.strip_prefix("-webkit-"));
  if hit.is_none() && blockish {
    match side {
      Some("center") if margin[1] == margin[3] => el = el.ml_auto().mr_auto(),
      Some("right") => el = el.ml_auto(),
      None if rtl_parent => el = el.ml_auto(),
      _ => {}
    }
  }
  let mut borders = parsed
    .borders
    .unwrap_or_else(|| units.borders(style, containing[0]));
  let sides = css::properties::BORDERS.map(|[width, kind, color]| (width, kind, color));
  let mut border_colors = parsed.border_colors;
  let mut border_kinds = sides.map(|(_, kind, _)| style.get(kind).unwrap_or("none"));
  // The box lays out in its turned frame. Its margins stay on the page.
  let page = [padding, borders];
  let turn = turn(&cx, margin, padding, borders);
  if let Some(turn) = &turn {
    padding = turn_sides(padding, turn.clockwise);
    borders = turn_sides(borders, turn.clockwise);
    border_colors = turn_sides(border_colors, turn.clockwise);
    border_kinds = turn_sides(border_kinds, turn.clockwise);
    el = el
      .pt(px(padding[0]))
      .pr(px(padding[1]))
      .pb(px(padding[2]))
      .pl(px(padding[3]));
  }
  if inline_box {
    let [above, below] = [padding[0] + borders[0], padding[2] + borders[2]];
    // Like browsers, padding and borders of an inline box hang outside its line, hence the negative
    // margins.
    margin[0] = -above;
    margin[2] = -below;
    if hit.is_none() {
      el = el.mt(px(margin[0])).mb(px(margin[2]));
      if extras.generated.is_none()
        && [1, 3]
          .into_iter()
          .all(|side| margin[side] == 0. && padding[side] == 0. && borders[side] == 0.)
      {
        el.style().collapse |= renderer::Collapse::EMPTY_LINE;
      }
      // Like Chrome, an empty inline box with inline margins, padding or borders makes a line, so it
      // takes the line height and its baseline.
      if extras.generated.is_none()
        && cx.empty_inline()
        && !crate::render::inline::makes_no_line(doc, styles, id)
      {
        let [ascent, descent, _] = text
          .line_metrics(text.face(&parsed.face), px(units.font.em * pixel_ratio))
          .map(f32::from);
        let lead = ((units.font.lh * pixel_ratio - ascent - descent) / 2.).floor();
        let baseline = (lead + ascent) / pixel_ratio;
        let mut mark = renderer::node()
          .h(px(baseline))
          .mb(px(-baseline))
          .baseline(renderer::Baseline::Bottom);
        mark.style().baseline_source = true;
        el = el.min_h(px(units.font.lh + above + below)).child(mark);
      }
    }
    let same = border_colors.iter().all(|color| *color == border_colors[0]);
    // A border image replaces the normal border.
    let imaged = style
      .get(Prop::BORDER_IMAGE_SOURCE)
      .is_some_and(|value| value != "none");
    let border = if same && !imaged && borders.iter().any(|width| *width > 0.) {
      border_colors[0]
    } else {
      renderer::Color::TRANSPARENT
    };
    if border.a > 0. || inline_fill.a > 0. {
      let font = text.face(&parsed.face);
      let size_px = px(units.font.em);
      let metrics = text.metrics(font);
      let height = metrics.ascent * size_px.0 - metrics.descent * size_px.0;
      let line_height = units.font.lh;
      let radii = crate::render::effects::clip::radii(style, &units, || containing);
      let (sides, pad_y, fill) = (borders, padding[0] + padding[2], inline_fill);
      let dashed = matches!(border_kinds[0], "dashed");
      el = el.child(
        renderer::canvas(
          |_, _| (),
          move |bounds, _, window| {
            let step = px(line_height.max(1.));
            let mask = window.content_mask().bounds;
            let quad = size(
              bounds.size.width + px(sides[1] + sides[3]),
              px(height + above + below),
            );
            let start = bounds.top() + px((line_height - height) / 2. - sides[0]);
            let lines = (((bounds.size.height - px(pad_y)) / step).round() as usize).max(1);
            for line in 0..lines {
              let top = start + step * line as f32;
              if top > mask.bottom() {
                window.cull();
                break;
              }
              if top + quad.height < mask.top() {
                window.cull();
                continue;
              }
              window.draw_box(
                Rect::new(point(bounds.left() - px(sides[3]), top), quad),
                radii.resolve(quad),
                fill,
                renderer::Border {
                  widths: renderer::Edges {
                    top: px(sides[0]),
                    right: px(sides[1]),
                    bottom: px(sides[2]),
                    left: px(sides[3]),
                  },
                  color: border,
                  style: if dashed {
                    renderer::BorderStyle::Dashed
                  } else {
                    renderer::BorderStyle::Solid
                  },
                  sides: 0,
                },
              );
            }
          },
        )
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .size_full(),
      );
      if same {
        border_colors = [renderer::Color::TRANSPARENT; 4];
      }
    }
  }
  let (mut el, native) = native_control(
    &cx,
    el,
    input,
    appkit,
    &mut padding,
    &mut borders,
    &mut border_kinds,
    &mut border_colors,
  );
  let legend = (node.tag == "fieldset")
    .then(|| legend(doc, styles, id))
    .flatten();
  let (mut band, mut shift) = (0., 0.);
  let anon = crate::render::layout::size::band(doc, styles, id).is_some();
  if let Some((_, room, _, middle)) = legend {
    // Warning: borders snap to device pixels, and the band must not.
    band = room;
    if turn.is_none() {
      shift = (middle - borders[0] / 2.).max(0.);
    }
    padding[0] += band;
    el = el.pt(px(padding[0]));
    if let Some(color) = el.style().background.take() {
      clipped_fill = Some((color, 0));
    }
  }
  let boxed = boxed && !anon;
  let paint_padding = [padding[0] - band, padding[1], padding[2], padding[3]];
  let shifted = |child: &mut Child| {
    if let Child::Node(node) = child
      && shift > 0.
    {
      let style = node.style();
      if let renderer::Length::Px(top) = style.inset.top {
        style.inset.top = (top + px(shift)).into();
      }
      if style.inset.bottom == renderer::Length::Auto {
        (style.inset.bottom, style.size.height) = (px(0.).into(), renderer::Length::Auto);
      }
    }
  };
  let border_image = hit
    .is_none()
    .then(|| crate::render::paint::background::border_image(style, units, id, 0, borders, view))
    .flatten();
  if border_image.is_some() {
    border_colors = [renderer::Color::TRANSPARENT; 4];
  }
  if hit.is_none() {
    el = el
      .border_t(px(borders[0]))
      .border_r(px(borders[1]))
      .border_b(px(borders[2]))
      .border_l(px(borders[3]));
  }
  let visible = (0..4).filter(|&side| borders[side] > 0.);
  let first = visible.clone().next();
  // Borders draw as their own child when the box can't draw them: shaded or mixed styles, or image layers
  // that reach under the border and must paint below it.
  let shaded = legend.is_some() && first.is_some()
    || visible.clone().any(|side| {
      matches!(border_kinds[side], "groove" | "ridge" | "inset" | "outset")
        || first.is_some_and(|first| border_kinds[side] != border_kinds[first])
    })
    || first.is_some()
      && style
        .get(Prop::BACKGROUND_IMAGE)
        .is_some_and(|value| value != "none")
      && css::value::tokens::components(
        style
          .get(Prop::BACKGROUND_CLIP)
          .filter(|clip| !clip.is_empty())
          .unwrap_or("border-box"),
        ',',
      )
      .iter()
      .any(|clip| !matches!(clip.trim(), "padding-box" | "content-box"));
  if hit.is_none()
    && let Some(first) = first
  {
    if !shaded
      && visible
        .clone()
        .all(|side| border_colors[side] == border_colors[first])
    {
      el = el.border_color(border_colors[first]);
      el.style().border_style = crate::render::effects::border_style(border_kinds[first]);
    } else {
      el = el.border_color(renderer::Color::TRANSPARENT);
    }
  }
  let extra = if style
    .get(Prop::BOX_SIZING)
    .is_some_and(|value| value == "border-box")
  {
    [0.; 2]
  } else {
    let [padding, borders] = match turn {
      Some(_) => page,
      // Like Chrome, the band of a legend takes room from a height of the content box.
      None => [
        [padding[0] - band, padding[1], padding[2], padding[3]],
        borders,
      ],
    };
    [
      padding[1] + padding[3] + borders[1] + borders[3] - reserved[1] - opposite,
      padding[0] + padding[2] + borders[0] + borders[2] - reserved[0],
    ]
  };
  // Like Chrome, a ratio is of the box of `box-sizing`, so layout adds the padding and borders of a content box.
  if hit.is_none()
    && extra != [0.; 2]
    && turn.is_none()
    && style::role(styles, id) != style::CELL
    && style
      .get(Prop::ASPECT_RATIO)
      .is_some_and(|value| value != "auto" && !(value.contains("auto") && natural_ratio.is_some()))
  {
    el.style().content_box = true;
  }
  // The left and right insets of a positioned box take room from its width.
  let inset_x = [Prop::LEFT, Prop::RIGHT].map(|prop| {
    style
      .get(prop)
      .filter(|_| position.is_absolute())
      .and_then(|v| units.resolve(v, containing[0]))
  });
  let mut fr = Frame {
    padding,
    borders,
    margin,
    extra,
    turn,
    inset_x,
    natural_ratio,
  };
  if editable {
    let chrome = [
      padding[1] + padding[3] + borders[1] + borders[3],
      padding[0] + padding[2] + borders[0] + borders[2],
    ];
    let auto = [Prop::WIDTH, Prop::HEIGHT].map(|prop| {
      style.get(prop).is_none_or(|v| {
        v == "auto"
          || matches!(v, "min-content" | "max-content" | "fit-content")
          || prop == Prop::HEIGHT && css::value::content_size(v)
      })
    });
    let percent = style.get(Prop::WIDTH).is_some_and(|v| v.ends_with('%'));
    // Layout adds the padding and borders to the width of a content box.
    let inner = match el.style_ref().content_box {
      true => chrome,
      false => [0.; 2],
    };
    let [width, height] = field_size(
      doc,
      id,
      style,
      &units,
      text,
      pixel_ratio,
      auto[0] || percent,
      None,
    );
    if auto[0] {
      if !cx.stretched(0)
        && !(position.is_absolute()
          && [Prop::LEFT, Prop::RIGHT]
            .iter()
            .all(|&prop| style.get(prop).is_some_and(|value| value != "auto")))
      {
        el = el.w(px(width + chrome[0] - inner[0]));
      } else if grid_parent {
        // A stretched field of a grid takes its width as its content sizes.
        el = el.child(crate::render::paint::field::natural_width(
          px(width),
          px(width),
        ));
      }
      if let Some(min) = fr
        .floor(&cx, 0, width + chrome[0])
        .filter(|_| node.tag != "textarea")
      {
        el = el.min_w(px(min - inner[0]));
      }
    } else if percent {
      el = el.child(crate::render::paint::field::natural_width(
        px(width),
        px(0.),
      ));
    }
    // Like Chrome, a textarea in a flex line has the baseline of its first line.
    if flex_parent && node.tag == "textarea" {
      let above = above(reader, &units, &parsed);
      let mut mark = renderer::node()
        .w(px(0.))
        .h(px(above))
        .mb(px(-above))
        .baseline(renderer::Baseline::Bottom);
      mark.style().baseline_source = true;
      el = el.child(mark);
    }
    if auto[1] && (node.tag != "textarea" || style.get(Prop::FIELD_SIZING) != Some("content")) {
      el = el.min_h(px(height + chrome[1] - inner[1]));
    }
  }
  let basis = || {
    [Prop::WIDTH, Prop::HEIGHT].map(|prop| {
      let base = containing[usize::from(prop == Prop::HEIGHT)];
      style
        .get(prop)
        .and_then(|length| units.resolve(length, base))
        .unwrap_or(base)
    })
  };
  let mut radius = parsed
    .radii
    .unwrap_or_else(|| crate::render::effects::clip::radii(style, &units, basis));
  let upright = radius;
  if let Some(turn) = &fr.turn {
    radius = turn_corners(radius, turn.clockwise);
  }
  if hit.is_none() {
    el.style().corner_radii = radius;
  }
  if native.as_ref().is_some_and(|look| look.boxed) {
    el.style().corner_radii = renderer::Corners::all(px(2. * units.font.zoom).into()).into();
  }
  let mut inner_shadows = Vec::new();
  if hit.is_some()
    && let Some(value) = style.get(Prop::BOX_SHADOW)
  {
    inner_shadows = css::value::box_shadows(&units, value, true);
  }
  // A stretched auto grid track gets its height from layout, so keep the percentage until then.
  let line_base = if display.is_inline_box()
    && [Prop::HEIGHT, Prop::MIN_HEIGHT, Prop::MAX_HEIGHT]
      .iter()
      .any(|&prop| style.get(prop).is_some_and(|value| value.contains('%')))
    && !flex_parent
    && !grid_parent
    && !position.is_absolute()
  {
    let definite = definite_line(doc, styles, id);
    reader.log(Query::LineBase(id as u32), 0, hashed(definite));
    match definite {
      Some(true) => Some(true),
      None => Some(false),
      Some(false) => None,
    }
  } else {
    None
  };
  // The content of a details box is in a slot of auto height, so its percent heights and offsets are `auto`.
  let in_details = !flex_parent
    && !grid_parent
    && node.tag != "summary"
    && !position.is_absolute()
    && parent.is_some_and(|parent| doc.nodes[parent].tag == "details");
  el = props(&cx, &mut fr, el, &mut inner_shadows, line_base, in_details);
  if plain {
    // The tracks, placement and alignment of the grid.
    if hit.is_none() {
      let mut grid = renderer::GridStyle {
        column_flow: style
          .get(Prop::GRID_AUTO_FLOW)
          .is_some_and(|v| v.contains("column")),
        dense: style
          .get(Prop::GRID_AUTO_FLOW)
          .is_some_and(|v| v.contains("dense")),
        justify_items: grid::align(style.get(Prop::JUSTIFY_ITEMS), true, rtl),
        ..Default::default()
      };
      let rows: Vec<Vec<&str>> = style
        .get(Prop::GRID_TEMPLATE_AREAS)
        .unwrap_or_default()
        .split(['"', '\''])
        .skip(1)
        .step_by(2)
        .map(css::value::area_cells)
        .collect();
      let mut regions: Vec<(&str, [usize; 4])> = Vec::new();
      for (y, row) in rows.iter().enumerate() {
        for (x, &cell) in row.iter().enumerate().filter(|(_, cell)| **cell != ".") {
          match regions.iter_mut().find(|(name, _)| *name == cell) {
            Some((_, region)) => {
              *region = [
                region[0].min(x),
                region[1].min(y),
                region[2].max(x + 1),
                region[3].max(y + 1),
              ]
            }
            None => regions.push((cell, [x, y, x + 1, y + 1])),
          }
        }
      }
      // Like Chrome, a table without columns has no border spacing, and one without rows none between rows.
      let mut bare = [false; 2];
      if style::table_box(style::role(styles, id)) {
        let mut width = |node: usize| {
          let value = styles.values[node].get(Prop::WIDTH)?;
          grid::length(&styles.lengths[node], value, el.style()).filter(|_| value != "auto")
        };
        let kind = |node: usize| match doc.nodes[node].tag.as_str() {
          "colgroup" => Display::TableColumnGroup,
          "col" => Display::TableColumn,
          _ => styles.values[node].display().unwrap_or(Display::Other),
        };
        let mut columns = Vec::new();
        for &group in &node.children {
          let cols = match kind(group) {
            Display::TableColumnGroup => &doc.nodes[group].children[..],
            Display::TableColumn => std::slice::from_ref(&group),
            _ => continue,
          };
          let start = columns.len();
          for &col in cols
            .iter()
            .filter(|&&col| kind(col) == Display::TableColumn)
          {
            let size = width(col).unwrap_or(renderer::Length::Auto);
            columns.extend(std::iter::repeat_n(
              size,
              style::span(&doc.nodes[col], "span"),
            ));
          }
          if columns.len() == start {
            let size = width(group).unwrap_or(renderer::Length::Auto);
            columns.extend(std::iter::repeat_n(
              size,
              style::span(&doc.nodes[group], "span"),
            ));
          }
          columns.truncate(4096);
        }
        let rows = style::table_rows(doc, styles, id);
        let rows: Vec<_> = (rows.into_iter())
          .filter(|&[row, group]| row != group)
          .map(|[row, group]| {
            let height = styles.values[row]
              .get(Prop::HEIGHT)
              .filter(|v| !v.contains('%'))
              .and_then(|v| styles.lengths[row].resolve(v, 0.))
              .filter(|height| *height > 0.);
            (
              [row, group].map(|node| node as u32),
              px(height.unwrap_or(0.)),
            )
          })
          .collect();
        let cells = flat.iter().any(|&child| {
          let kid = &doc.nodes[child];
          match style::role(styles, child) {
            style::CELL => true,
            style::CAPTION => false,
            _ if kid.tag == "#text" => !kid.text.trim_ascii().is_empty(),
            _ => {
              !kid.tag.starts_with('#')
                && !matches!(kid.tag.as_str(), "col" | "colgroup")
                && styles.flags[child] & style::DISPLAY_NONE == 0
            }
          }
        });
        let open = cells || !columns.is_empty();
        bare = [!open, !open || !cells && rows.is_empty()];
        grid.table = Some(Box::new(renderer::GridTable {
          columns,
          fixed: style.get(Prop::TABLE_LAYOUT) == Some("fixed")
            && style
              .get(Prop::WIDTH)
              .is_some_and(|v| !matches!(v, "auto" | "fit-content")),
          rows,
          anonymous: style::role(styles, id) >= 10,
          boxed: style::role(styles, id) == 3,
          height: renderer::Length::Auto,
        }));
      }
      grid.axes[0].areas = rows.iter().map(Vec::len).max().unwrap_or(0).min(4096) as u16;
      grid.axes[1].areas = rows.len().min(4096) as u16;
      for (axis, (template, auto)) in [
        (Prop::GRID_TEMPLATE_COLUMNS, Prop::GRID_AUTO_COLUMNS),
        (Prop::GRID_TEMPLATE_ROWS, Prop::GRID_AUTO_ROWS),
      ]
      .into_iter()
      .enumerate()
      {
        let own = &mut grid.axes[axis];
        own.area_names = (2 * regions.len()).min(4096) as u16;
        for (cell, region) in &regions {
          own.names.extend([
            (grid::name([cell, "-start"]), region[axis] as u16),
            (grid::name([cell, "-end"]), region[axis + 2] as u16),
          ]);
        }
        match style
          .get(template)
          .unwrap_or("none")
          .strip_prefix("subgrid")
        {
          // Like Chrome, a grid that is not an item of a grid, a fieldset, whose grid is its anonymous content box,
          // and a grid with a formatting context of its own are no subgrids, and their template is `none`.
          Some(value)
            if grid_parent
              && !position.is_absolute()
              && !style.get(Prop::CONTAIN).is_some_and(|value| {
                ["layout", "paint", "strict", "content"]
                  .iter()
                  .any(|kind| value.contains(kind))
              })
              && !style
                .get(Prop::CONTAINER_TYPE)
                .is_some_and(|value| matches!(value, "size" | "inline-size"))
              && style
                .get(Prop::CONTENT_VISIBILITY)
                .is_none_or(|value| value == "visible")
              && node.tag != "fieldset" =>
          {
            own.subgrid = true;
            // Each list is a line, and name 0 marks it, also when it is empty.
            let names = |lists: &[&str], names: &mut Vec<(u32, u16)>| {
              for (line, list) in lists.iter().enumerate() {
                names.push((0, line as u16));
                names.extend(
                  list
                    .split_whitespace()
                    .map(|word| (grid::name([word, ""]), line as u16)),
                );
              }
            };
            let (lists, fill) = css::value::subgrid_lists(value);
            names(&lists, &mut own.names);
            if let Some((at, lists)) = fill {
              let mut repeated = Vec::new();
              names(&lists, &mut repeated);
              own.repeat = Some(Box::new(renderer::AutoRepeat {
                at: at as u16,
                tracks: Vec::new(),
                names: repeated,
                before: 0,
                fit: false,
              }));
            }
          }
          Some(_) => {}
          None => grid::tracks(
            &units,
            style.get(template).unwrap_or("none"),
            el.style(),
            own,
            false,
          ),
        }
        let mut implicit = renderer::GridAxis::default();
        grid::tracks(
          &units,
          style.get(auto).unwrap_or("auto"),
          el.style(),
          &mut implicit,
          true,
        );
        own.auto = implicit.tracks;
      }
      let content = |prop| {
        let value = style.get(prop)?;
        let safe = value.starts_with("safe ");
        use renderer::AlignContent::*;
        let justify = prop == Prop::JUSTIFY_CONTENT;
        let align = match value
          .trim_start_matches("safe ")
          .trim_start_matches("unsafe ")
        {
          "center" => Center,
          "start" | "flex-start" => Start,
          "end" | "flex-end" => End,
          "left" if justify => [Start, End][usize::from(rtl)],
          "right" if justify => [End, Start][usize::from(rtl)],
          "space-between" => SpaceBetween,
          "space-around" => SpaceAround,
          "space-evenly" => SpaceEvenly,
          "stretch" => Stretch,
          _ => return None,
        };
        Some((align, safe))
      };
      let [justify, aligned] = [Prop::JUSTIFY_CONTENT, Prop::ALIGN_CONTENT].map(content);
      grid.safe = [justify, aligned].map(|value| value.is_some_and(|(_, safe)| safe));
      let own = el.style();
      own.justify_content = justify.map(|(value, _)| value);
      own.align_content = aligned.map(|(value, _)| value);
      own.align_items = grid::align(style.get(Prop::ALIGN_ITEMS), false, rtl);
      for (prop, gap) in [Prop::COLUMN_GAP, Prop::ROW_GAP].into_iter().enumerate() {
        let value = match style.get(gap).filter(|value| *value != "normal") {
          None if grid.axes[prop].subgrid => Some(renderer::Length::Auto),
          value => value.and_then(|value| grid::length(&units, value, el.style())),
        }
        .unwrap_or(renderer::Length::Px(px(0.)));
        let own = el.style();
        let gap = if bare[prop] {
          renderer::Length::Px(px(0.))
        } else {
          value
        };
        let size = &mut own.gap;
        *[&mut size.width, &mut size.height][prop] = gap;
        if let (true, renderer::Length::Px(spacing)) = (bare[prop], value) {
          let padding = &mut own.padding;
          let sides = match prop {
            0 => [&mut padding.left, &mut padding.right],
            _ => [&mut padding.top, &mut padding.bottom],
          };
          for side in sides {
            *side = match *side {
              renderer::Length::Px(at) => renderer::Length::Px(at - spacing),
              renderer::Length::Calc(share, at) => renderer::Length::Calc(share, at - spacing),
              renderer::Length::Fraction(share) => renderer::Length::Calc(share, -spacing),
              other => other,
            };
          }
        }
      }
      #[cfg(debug_assertions)]
      {
        let mut seen = rustc_hash::FxHashMap::<u32, String>::default();
        let lines = [Prop::GRID_TEMPLATE_COLUMNS, Prop::GRID_TEMPLATE_ROWS]
          .into_iter()
          .filter_map(|prop| style.get(prop))
          .flat_map(|value| value.split(['[', ']']).skip(1).step_by(2))
          .flat_map(str::split_whitespace)
          .map(str::to_owned);
        let areas =
          (regions.iter()).flat_map(|(cell, _)| [format!("{cell}-start"), format!("{cell}-end")]);
        for word in lines.chain(areas) {
          let old = seen.insert(grid::name([&word, ""]), word.clone());
          debug_assert!(
            old.as_ref().is_none_or(|old| *old == word),
            "grid line names {old:?} and {word} get one number"
          );
        }
      }
      if let Some(table) = grid.table.as_mut().filter(|table| !table.anonymous) {
        let own = el.style();
        table.height = std::mem::replace(&mut own.size.height, renderer::Length::Auto);
        // Warning: parents see an `auto` height, so a table with a height must not stretch to its flex line or area.
        if table.height != renderer::Length::Auto && cx.stretches(1) {
          own.align_self = Some(renderer::AlignItems::FlexStart);
        }
      }
      el.style().grid = Some(std::rc::Rc::new(grid));
    }
  }
  // Like Chrome, a ratio gives the height in which the rows of a grid size, and the height of other boxes but table
  // parts and replaced boxes, and a taller content makes the box taller, unless it scrolls.
  let own = el.style_ref();
  if hit.is_none()
    && (plain
      || style::role(styles, id) == 0
        && node.tag != "svg"
        && natural.is_none()
        && !editable
        && style
          .overflow_y()
          .is_none_or(|value| value == Overflow::Visible))
    && own
      .sizing
      .as_ref()
      .is_none_or(|sizing| sizing.width.is_none() && sizing.height.is_none())
    && own.size.height == renderer::Length::Auto
    && own.min_size.height == renderer::Length::Auto
    && let Some(ratio) = own.aspect_ratio
  {
    let own = el.style();
    own.aspect_ratio = None;
    // Like Chrome, an absolute box with a known width takes the height of its ratio, not the one of its insets.
    let auto = renderer::Length::Auto;
    if own.position == renderer::Position::Absolute
      && (own.size.width != auto || own.inset.left != auto && own.inset.right != auto)
      && own.inset.top != auto
    {
      own.inset.bottom = auto;
    }
    let (limits_key, width_limits) = own
      .sizing
      .take()
      .and_then(std::rc::Rc::into_inner)
      .map_or((0, None), |sizing| (sizing.key, sizing.width_limits));
    own.sizing = Some(std::rc::Rc::new(renderer::Sizing {
      width_limits,
      key: hashed(("ratio", ratio.to_bits(), limits_key)),
      width: None,
      height: Some(Box::new(|height| height)),
      ratio: Some(ratio),
      definite: true,
    }));
  }
  if hit.is_none() && grid_parent {
    let replaced = node.tag == "svg" || natural.is_some() && node.tag != "input";
    // Like Chrome, a table of `auto` width stretches in its area, but not below its content.
    let fill =
      style::table_box(style::role(styles, id)) && style.get(Prop::WIDTH) == Some("fit-content");
    let own = (u8::from(replaced) * renderer::GridItem::REPLACED)
      | (u8::from(fill) * renderer::GridItem::FILL);
    let rtl = reader.parent(id, Prop::DIRECTION) == Some("rtl");
    let found = parent
      .filter(|&parent| style::table_box(style::role(styles, parent)))
      .map(|_| grid::table_cell(doc, styles, id));
    reader.log(Query::Lane, depth, hashed(found));
    let table = found.map(|found| {
      // `calc(1 / 2 * 100%)` is a share too. Like Chrome, other math with percentages is `auto`.
      let width = match style.get(Prop::WIDTH).filter(|_| found.2 == 0) {
        Some(value) if value.contains('%') => {
          match (cx::percentage(value), units.resolve(value, 0.)) {
            (Some(percent), _) => renderer::CellWidth::Share((percent / 100.).to_bits()),
            (None, Some(offset))
              if offset == 0.
                && !(["min(", "max(", "clamp("]
                  .iter()
                  .any(|name| value.contains(name))
                  && (value.as_bytes().windows(2))
                    .any(|pair| pair[0].is_ascii_digit() && pair[1].is_ascii_alphabetic())) =>
            {
              let share = units.resolve(value, 100.).unwrap_or(0.) / 100.;
              renderer::CellWidth::Share(share.to_bits())
            }
            _ => renderer::CellWidth::Auto,
          }
        }
        Some(value) => units
          .resolve(value, 0.)
          .map_or(renderer::CellWidth::Auto, |width| {
            // Like Chrome, percent padding counts as 0 in the width that a cell gives its column, and so does the
            // half of a collapsed border that its neighbor shares.
            let side = match fr.extra[0] {
              0. => 0.,
              extra => {
                let fixed = units.edges(style, css::properties::PADDING, 0.);
                let shared = match super::query::collapses(doc, styles, id) {
                  true => (fr.borders[1] + fr.borders[3]) / 2.,
                  false => 0.,
                };
                extra - fr.padding[1] - fr.padding[3] + fixed[1] + fixed[3] - shared
              }
            };
            renderer::CellWidth::Px((width.max(0.) + side).to_bits())
          }),
        None => renderer::CellWidth::Auto,
      };
      // Like Chrome, the height of a cell is a least height, and its `min-height` and `max-height` don't apply.
      let own = el.style();
      if found.2 == 0 {
        own.min_size.height = std::mem::replace(&mut own.size.height, renderer::Length::Auto);
        own.max_size.height = renderer::Length::Auto;
      }
      // Like Chrome, a cell has no margins, but collapsed borders overlap by theirs.
      if found.2 == 0 && !super::query::collapses(doc, styles, id) {
        let zero = renderer::Length::Px(px(0.));
        el.style().margin = renderer::Edges {
          top: zero,
          right: zero,
          bottom: zero,
          left: zero,
        };
      }
      (found.0, found.1, found.2, width)
    });
    el = grid::grid_item(style, rtl, el, own, table);
  }
  if let Some(turn) = &fr.turn {
    el.style().corner_radii = upright;
    turn_style(el.style(), turn);
  }
  // In a frame turned clockwise, the lines and blocks of `vertical-lr` go from the bottom.
  if style.get(Prop::WRITING_MODE) == Some("vertical-lr") && flow {
    if all_inline {
      el.style().align_content = Some(renderer::AlignContent::FlexEnd);
    } else {
      el.style().flex_direction = renderer::FlexDirection::ColumnReverse;
    }
  }
  if let Some(natural) = natural {
    el = natural_box(&cx, &fr, el, natural, line_base);
  }
  if block_size.is_some() && natural.is_none() {
    for (axis, size, sides) in [(0, Prop::WIDTH, [3, 1]), (1, Prop::HEIGHT, [0, 2])] {
      let [start, end] = sides.map(|side| {
        style
          .get([Prop::TOP, Prop::RIGHT, Prop::BOTTOM, Prop::LEFT][side])
          .and_then(|value| units.resolve(value, containing[axis]))
      });
      if style.get(size).is_none_or(|value| value == "auto")
        && let (Some(start), Some(end)) = (start, end)
      {
        let length =
          px((containing[axis] - start - end - margin[sides[0]] - margin[sides[1]]).max(0.));
        el = if axis == 0 {
          el.w(length)
        } else {
          el.h(length)
        };
      }
    }
  }
  let replaced = natural.is_some()
    || matches!(
      node.tag.as_str(),
      "svg" | "input" | "button" | "select" | "textarea" | "progress" | "meter"
    );
  let auto = [Prop::MARGIN_LEFT, Prop::MARGIN_RIGHT]
    .map(|prop| style.get(prop).is_some_and(|value| value == "auto"));
  if hit.is_none()
    && auto.contains(&true)
    && !flex_parent
    && !grid_parent
    && matches!(
      display,
      Display::Block | Display::Flex | Display::Grid | Display::ListItem | Display::FlowRoot
    )
    && style.get(Prop::WIDTH).is_none_or(|value| value == "auto")
    && !position.is_absolute()
    && style.get(Prop::FLOAT).is_none_or(|value| value == "none")
    && !replaced
  {
    if auto == [true, true] || margin[1] + margin[3] == 0. {
      el = el.w(relative(1.));
    } else {
      let style = el.style();
      (style.margin.left, style.margin.right) = (px(margin[3]).into(), px(margin[1]).into());
    }
  }
  if flex_parent
    && matches!(
      node.tag.as_str(),
      "img" | "video" | "canvas" | "iframe" | "svg" | "embed" | "object"
    )
    && [Prop::WIDTH, Prop::MAX_WIDTH]
      .into_iter()
      .any(|prop| style.get(prop).is_some_and(|value| value.contains('%')))
    && style
      .get(Prop::FLEX_BASIS)
      .is_none_or(|value| value == "auto")
    && node.parent.is_some()
    && reader
      .parent(id, Prop::FLEX_DIRECTION)
      .is_none_or(|value| value.starts_with("row"))
    && let width @ (renderer::Length::Px(_) | renderer::Length::Calc(..)) = el.style().size.width
  {
    el.style().flex_basis = width;
    el.style().size.width = renderer::Length::Auto;
  }
  if hit.is_none()
    && !flex_parent
    && !grid_parent
    && !position.is_absolute()
    && display.is_inline()
    && let Some(parent) = node.parent
  {
    el = vertical_align(&cx, &fr, el, parent, replaced, check, input, &native);
  }
  if legend.is_some() && !el.style_ref().box_shadow.is_empty() {
    let shadows = std::mem::take(&mut el.style().box_shadow);
    let mut shade = renderer::canvas(
      |_, _| (),
      move |bounds, _, window| {
        let outer = Rect::between(
          bounds.origin - point(px(borders[3]), px(borders[0])),
          bounds.bottom_right() + point(px(borders[1]), px(borders[2])),
        );
        window.draw_shadows(outer, radius.resolve(outer.size), &shadows, false);
      },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into();
    shifted(&mut shade);
    el = el.child(shade);
  }
  if let Some((color, clip)) = clipped_fill {
    let inset = std::array::from_fn::<_, 4, _>(|side| {
      px([0., borders[side], borders[side] + paint_padding[side]][usize::from(clip)])
    });
    let mut fill = renderer::canvas(
      |_, _| (),
      move |bounds, _, window| {
        let outer = Rect::between(
          bounds.origin - point(px(borders[3]), px(borders[0])),
          bounds.bottom_right() + point(px(borders[1]), px(borders[2])),
        );
        let fill = Rect::between(
          outer.origin + point(inset[3], inset[0]),
          outer.bottom_right() - point(inset[1], inset[2]),
        );
        let corners = radius
          .resolve(outer.size)
          .inset(inset[0], inset[1], inset[2], inset[3])
          .fit(fill.size);
        window.draw_box(fill, corners, color, renderer::Border::default());
      },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    if boxed {
      fill.style().escape = renderer::Escape::OUTLINE;
    }
    let mut fill = fill.into();
    shifted(&mut fill);
    el = el.child(fill);
  }
  let layers = canvas.map_or(style, |source| &styles.values[source]);
  let mut background = Vec::new();
  if let Some(color) = text_fill {
    background.push(
      renderer::canvas(
        |_, _| (),
        move |bounds, _, window| {
          let outer = Rect::between(
            bounds.origin - point(px(borders[3]), px(borders[0])),
            bounds.bottom_right() + point(px(borders[1]), px(borders[2])),
          );
          window.draw_box(
            outer,
            radius.resolve(outer.size),
            color,
            renderer::Border::default(),
          );
        },
      )
      .absolute()
      .top_0()
      .left_0()
      .size_full()
      .into(),
    );
  }
  if !propagated
    && layers
      .get(Prop::BACKGROUND_IMAGE)
      .is_some_and(|value| value != "none")
  {
    let base = view
      .store
      .borrow()
      .page_state(view.id)
      .and_then(|state| state.base.clone());
    background.extend(css_background(
      layers,
      canvas.map_or(units, |source| styles.lengths[source]),
      id,
      0,
      if canvas.is_some() {
        Default::default()
      } else {
        radius
      },
      [borders, paint_padding, [0.; 4]],
      view.clone(),
      base.as_ref(),
      &view.store.borrow().app.assets,
      canvas.is_some(),
    ));
  }
  // As in Chrome, the background of a scroll container doesn't scroll with the content or add to its scroll
  // range, unless it is `local`.
  if boxed
    && !text_clip
    && !layers
      .get(Prop::BACKGROUND_ATTACHMENT)
      .is_some_and(|value| value.contains("local"))
  {
    for layer in &mut background {
      if let Child::Node(node) = layer {
        node.style().escape = renderer::Escape::OUTLINE;
      }
    }
  }
  if text_clip {
    el = el.child(
      renderer::node()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .children(background)
        .hooks(crate::render::paint::Effected {
          effect: renderer::PaintEffect {
            text_mask: true,
            ..Default::default()
          },
          backdrop: None,
        }),
    );
  } else {
    background.iter_mut().for_each(shifted);
    el = el.children(background);
  }
  if !inner_shadows.is_empty() {
    let mut shadows = inset_shadows(inner_shadows, radius, borders);
    shifted(&mut shadows);
    el = el.child(shadows);
  }
  let mut border_image = border_image.map(Child::from);
  border_image.iter_mut().for_each(shifted);
  el = el.children(border_image);
  el = el.children(field_layer);
  el = el.children(content_layers);
  if let Some(fit) = picture {
    let inset = |side: usize| px(borders[side] + padding[side]);
    let corners = radius
      .to_pixels(size(px(basis()[0]), px(basis()[1])))
      .inset(inset(0), inset(1), inset(2), inset(3));
    let cropped = matches!(fit, renderer::ObjectFit::Cover | renderer::ObjectFit::None);
    let mut image = renderer::node()
      .size_full()
      .hooks(crate::render::paint::Picture {
        id,
        view: view.clone(),
        source: crate::render::paint::Source::Element,
        fit,
        cropped: cropped.then_some(corners),
        position: style
          .get(Prop::OBJECT_POSITION)
          .filter(|value| !matches!(*value, "50% 50%" | "center" | "center center"))
          .map(|value| (value.into(), units)),
        pixelated: matches!(
          style.get(Prop::IMAGE_RENDERING),
          Some("pixelated" | "crisp-edges")
        ),
      });
    image.style().aspect_ratio = natural_ratio;
    if let Some(natural) = natural {
      image = natural_measure(&cx, image, natural);
    }
    if !cropped {
      image.style().corner_radii = renderer::Radii {
        x: corners.x.map(renderer::Length::Px),
        y: corners.y.map(renderer::Length::Px),
        shape: corners.shape,
      };
    }
    el = el.child(image);
  }
  if let Some(lines) = style
    .get(Prop::WEBKIT_LINE_CLAMP)
    .or_else(|| style.get(Prop::LINE_CLAMP))
    .and_then(|value| value.parse::<usize>().ok())
    .filter(|_| hit.is_none())
  {
    let text = el.text_style();
    text.set_white_space(renderer::WhiteSpace::Normal);
    text.set_line_clamp(Some(lines.max(1)));
    text.set_text_overflow(Some("…".into()));
  } else if hit.is_none()
    && style.get(Prop::TEXT_OVERFLOW) == Some("ellipsis")
    && matches!(style.get(Prop::WHITE_SPACE), Some("nowrap" | "pre"))
    && el.style_ref().overflow.x != renderer::Overflow::Visible
  {
    el.text_style().set_text_overflow(Some("…".into()));
  }
  if position == Position::Fixed && positioner.is_none() {
    let viewport = viewport();
    let inset = [Prop::LEFT, Prop::RIGHT, Prop::TOP, Prop::BOTTOM].map(|prop| {
      style.get(prop).and_then(|v| {
        units.resolve(
          v,
          viewport[usize::from(matches!(prop, Prop::TOP | Prop::BOTTOM))],
        )
      })
    });
    if style.get(Prop::WIDTH).is_none_or(|v| v == "auto")
      && let [Some(left), Some(right), ..] = inset
    {
      el = el.w(px((viewport[0] - left - right).max(0.)));
    }
    if style.get(Prop::HEIGHT).is_none_or(|v| v == "auto")
      && let [_, _, Some(top), Some(bottom)] = inset
    {
      el = el.h(px((viewport[1] - top - bottom).max(0.)));
    }
  }
  if style.get(Prop::OUTLINE_STYLE).is_some() {
    el = outline(&cx, &fr, el, radius);
  }
  if shaded
    || first.is_some_and(|first| {
      visible
        .clone()
        .any(|side| border_colors[side] != border_colors[first])
    })
  {
    // Like Chrome, the shades of an `<hr>` don't follow its `color`.
    let ink = (node.tag == "hr")
      .then(|| style.get(Prop::COLOR).and_then(css::value::color::paint))
      .flatten();
    let bands = bands(borders, border_colors, border_kinds, |color, dark| {
      match ink == Some(color) {
        true if dark => renderer::Color::hex(0x9a9a9aff),
        true => renderer::Color::hex(0xeeeeeeff),
        false => shade_border(color, dark),
      }
    });
    let mut border = border_canvas(
      bands,
      borders,
      radius,
      border_kinds.map(crate::render::effects::border_style),
      false,
      legend.map(|(legend, ..)| (legend, view.clone())),
    );
    // The overflow clip of the box is inside its border.
    if overflow != [renderer::Overflow::Visible; 2] && !anon {
      border.style().escape = renderer::Escape::OUTLINE;
    }
    let mut border = border.into();
    shifted(&mut border);
    el = el.child(border);
  }
  if native.is_some() || node.tag == "textarea" {
    el = control_layer(&cx, &fr, el, native);
  }
  let overscroll = overscroll(style);
  let handle = {
    let mut store = view.store.borrow_mut();
    let geometry = &mut store.state(view.id).geometry;
    geometry.scroll_zooms.entry(id).or_insert(units.font.zoom);
    let scroll = &mut geometry.scroll;
    if scrolls.contains(&true)
      || overflow.contains(&renderer::Overflow::Hidden)
        && (overscroll != renderer::Point::default()
          || (style.get(Prop::SCROLL_SNAP_TYPE)).is_some_and(|kind| kind != "none"))
    {
      Some(scroll.entry(id).or_default().clone())
    } else if overflow.contains(&renderer::Overflow::Hidden) {
      reader.log(
        Query::Scroll(id as u32),
        0,
        hashed(scrolled(scroll.get(&id))),
      );
      scroll.get(&id).cloned()
    } else {
      None
    }
  };
  let mut bars = None;
  let mut inner = anon.then(|| renderer::node().id(("fieldset", id)));
  if let Some(handle) = handle {
    let (scroller, [padding, borders]) = match inner.as_mut() {
      Some(inner) => (inner, [paint_padding, [0.; 4]]),
      None => (&mut el, [padding, borders]),
    };
    if !editable {
      *scroller = std::mem::take(scroller).track_scroll(&handle);
      if hit.is_none() {
        scroller.style().restrict_scroll_to_axis = true;
        scroller.style().overscroll = overscroll;
      }
    }
    bars = Some(scrollbar::Scrollbar {
      id,
      handle,
      look,
      axes: scrolls,
      reserved,
      borders,
      origin: [
        padding[3] - borders[1] - borders[3],
        padding[0] - borders[0] - borders[2],
      ],
      quiet: false,
    });
  }
  let mut bars = grid_bar.or(bars);
  let decorations = el.kids().len();
  if display == Display::ListItem {
    el = list_marker(&cx, &fr, el);
  }
  let content_box = || fr.content_box(&cx);
  let kind = style.get(Prop::CONTAINER_TYPE);
  let own = kind
    .is_some_and(|v| matches!(v, "inline-size" | "size"))
    .then(|| {
      let mut store = view.store.borrow_mut();
      let dom = store.state(view.id);
      // Block-axis units of an inline-size container use the next size container, or the viewport, so its own
      // height changes nothing.
      let inline = kind == Some("inline-size");
      let last = (dom.layout.cull.widths.get(&id))
        .map(|&[width, height]| [width, if inline { 0. } else { height }]);
      reader.log(
        Query::Width(id as u32),
        0,
        hashed(last.map(|size| size.map(f32::to_bits))),
      );
      let mut size = last.unwrap_or_else(content_box);
      if inline {
        size[1] = container[1];
      }
      dom.layout.containers.insert(id, size);
      size
    });
  if let Some(pseudos) = styles.generated(id).filter(|_| !skipped) {
    el = match pseudo_elements(&cx, &fr, el, &mut carry, pseudos, own) {
      ControlFlow::Continue(el) => el,
      ControlFlow::Break(done) => return done,
    };
  }
  let preserve = style
    .get(Prop::WHITE_SPACE)
    .is_some_and(|v| matches!(v, "pre" | "pre-wrap" | "break-spaces"))
    || node.tag == "pre";
  if hit.is_none()
    && !grid_parent
    && (node.tag == "#text" || display == Display::Inline && !flex_parent)
    && style
      .get(Prop::WHITE_SPACE)
      .is_none_or(|value| !matches!(value, "pre" | "nowrap"))
  {
    el = el.min_w(px(0.)).max_w(relative(1.)).flex_shrink(1.);
  }
  if preserve && node.text == "\n" {
    el = el.min_h(px(units.font.lh));
  }
  let inline =
    if skipped || editable || matches!(node.tag.as_str(), "svg" | "canvas" | "iframe" | "terminal")
    {
      None
    } else {
      cx.inline_text().filter(|data| {
        !data.text.is_empty() || {
          let found = content_editable(doc, id);
          reader.log(
            Query::Editable,
            found.map_or(1, |node| reader.scope_of(id, node)),
            hashed(found.is_some()),
          );
          found.is_some()
        }
      })
    };
  let hit_test = inline.is_some();
  let drag = style
    .get(Prop::APP_REGION)
    .is_some_and(|value| value == "drag");
  if hit.is_none()
    && (hit_test || node.tag == "#text")
    && !drag
    && {
      // Read the parent even with an explicit mode: an ancestor exit can set display: none without a
      // new revision.
      let (mode, origin) = styles.user_select[id];
      let origin = if origin == id {
        node.parent.unwrap_or(id)
      } else {
        origin
      };
      reader.log(
        Query::UserSelect,
        reader.scope_of(id, origin),
        hashed(mode as u8),
      );
      mode != style::UserSelect::None
    }
    && style.get(Prop::CURSOR).is_none_or(|value| value == "auto")
  {
    el = el.cursor(renderer::Cursor::Text);
  }
  let mut reach = crate::render::paint::Reach::Plain;
  let cell = (grid_parent) && style::role(styles, id) == style::CELL;
  // As in browsers, a button centers its content in its height, and `align-content` aligns it in a block.
  // Content that overflows starts at the top, unless the value says `unsafe`.
  let content = match style.get(Prop::ALIGN_CONTENT) {
    _ if !flow || cell => None,
    _ if node.tag == "button" => Some(renderer::AlignContent::Center),
    _ if display == Display::Inline => None,
    Some(value) if value.ends_with("center") || value.starts_with("space-") => {
      (value != "space-between").then_some(renderer::AlignContent::Center)
    }
    Some(value) if value.ends_with("end") => Some(renderer::AlignContent::FlexEnd),
    _ => None,
  };
  if let Some(data) = inline {
    el = paragraph(&cx, &fr, el, &mut carry, data, content);
  } else if drawable {
    // The children of a canvas with drawable content lay out as blocks at its content box, and take no room
    // in the canvas. The window doesn't show them: the page draws them with `drawElementImage()`.
    let mut content = content_box();
    for axis in 0..2 {
      if style
        .get([Prop::WIDTH, Prop::HEIGHT][axis])
        .is_none_or(|value| value == "auto")
        && let Some(natural) = natural
      {
        content[axis] = natural[axis];
      }
    }
    let boxes = flat
      .iter()
      .map(|&child| element(build, child, content, container));
    let holder = renderer::node()
      .absolute()
      .flex()
      .flex_col()
      .top(px(padding[0]))
      .right(px(padding[1]))
      .left(px(padding[3]))
      .children(boxes);
    el = el.child(holder.hooks(crate::render::paint::Undrawn(view.clone())));
  } else if (!node.children.is_empty() || carry.items.iter().any(Option::is_some))
    && !skipped
    && node.tag != "canvas"
    && node.tag != "terminal"
    && node.tag != "iframe"
    && node.tag != "svg"
    && !editable
  {
    el = children(
      &cx,
      &fr,
      el,
      &mut carry,
      own,
      preserve,
      &mut cut_parts,
      &mut reach,
    );
  }
  if let Some([width, height]) = intrinsic.filter(|size| skipped && size != &[0.; 2]) {
    el = el.child(renderer::node().w(px(width)).h(px(height)).flex_shrink_0());
  }
  if let Some([_, height]) = intrinsic.filter(|_| forced) {
    let sides = [
      padding[1] + padding[3] + borders[1] + borders[3],
      padding[0] + padding[2] + borders[0] + borders[2],
    ];
    // The last frame laid out the box without its contents. Before one, only the height is known.
    let size = last.map_or([None, Some(height)], |size| size.map(Some));
    let style = el.style();
    for (axis, value) in size.into_iter().enumerate() {
      if let Some(value) = value {
        let value = renderer::Length::Px(px(value + sides[axis]));
        let [size, min, max] = if axis == 0 {
          [
            &mut style.size.width,
            &mut style.min_size.width,
            &mut style.max_size.width,
          ]
        } else {
          [
            &mut style.size.height,
            &mut style.min_size.height,
            &mut style.max_size.height,
          ]
        };
        (*size, *min, *max) = (value, value, value);
      }
    }
  }
  if info[id].flags & cull::SKIPS != 0 && style.get(Prop::CONTENT_VISIBILITY) == Some("auto") {
    let mut clips: Vec<usize> = ancestors
      .iter()
      .filter(|&ancestor| {
        !viewport_overflow(doc, styles, ancestor)
          && styles.values[ancestor]
            .overflow()
            .into_iter()
            .any(|axis| axis.is_some_and(|value| value != Overflow::Visible))
      })
      .collect();
    clips.reverse();
    let clips = clips.into();
    if let Some(dom) = view.store.borrow_mut().page_state_mut(view.id) {
      let last = dom
        .layout
        .autos
        .get(&id)
        .map_or((0, [f32::NAN; 2]), |entry| entry.2);
      dom.layout.autos.insert(id, (chain.clone(), clips, last));
    }
  }
  carry.after.extend(
    carry
      .items
      .into_iter()
      .flatten()
      .map(|(order, decoration, _)| (order, decoration)),
  );
  carry.after.sort_by_key(|(order, _)| *order);
  el = el.children(carry.after.into_iter().map(|(_, decoration)| decoration));
  if hit.is_none() && (cell && flow || content.is_some()) {
    el.style().safe = node.tag == "button"
      || !cell
        && style
          .get(Prop::ALIGN_CONTENT)
          .is_some_and(|value| !value.starts_with("unsafe"));
    let align = match style.get(Prop::VERTICAL_ALIGN) {
      _ if !cell => content,
      Some("middle") => Some(renderer::AlignContent::Center),
      Some("bottom") => Some(renderer::AlignContent::FlexEnd),
      Some("top") => None,
      _ if grid_parent && parent.is_some_and(|at| style::table_box(style::role(styles, at))) => {
        el.style().align_self = Some(renderer::AlignItems::Baseline);
        None
      }
      _ => None,
    };
    if all_inline {
      el.style().align_content = align.or(Some(renderer::AlignContent::FlexStart));
    } else {
      el.style().justify_content = align;
    }
  }
  if let Some(mut inner) = inner {
    let mut content = el.take_children();
    let decorations = content.drain(..decorations).collect::<Vec<_>>();
    let key = legend.map(|(legend, ..)| renderer::NodeKey::from(legend));
    let legend = content.iter().position(|child| match child {
      Child::Node(node) => node.element_id() == key,
      Child::Kept(own) => Some(*own) == key,
    });
    let legend = legend.map(|at| content.remove(at));
    let (own, it) = (el.style(), inner.style());
    let negative = |length: renderer::Length| match length {
      renderer::Length::Px(value) => renderer::Length::Px(-value),
      renderer::Length::Calc(share, value) => renderer::Length::Calc(-share, -value),
      renderer::Length::Fraction(share) => renderer::Length::Fraction(-share),
      _ => px(0.).into(),
    };
    it.padding = own.padding;
    it.padding.top = px(paint_padding[0]).into();
    it.margin = renderer::Edges {
      top: negative(it.padding.top),
      right: negative(it.padding.right),
      bottom: negative(it.padding.bottom),
      left: negative(it.padding.left),
    };
    if let (renderer::Length::Px(top), renderer::Length::Px(bottom)) =
      (it.padding.top, it.padding.bottom)
    {
      it.size.height = renderer::Length::Calc(1., top + bottom);
    }
    it.bars = std::mem::take(&mut own.bars);
    it.overflow = std::mem::take(&mut own.overflow);
    it.clip_margin = own.clip_margin.take();
    it.grid = own.grid.take();
    it.columns = own.columns.take();
    it.collapse = std::mem::take(&mut own.collapse);
    it.gap = std::mem::replace(
      &mut own.gap,
      renderer::Size::new(px(0.).into(), px(0.).into()),
    );
    (it.display, it.flex_direction, it.flex_wrap, it.block) =
      (own.display, own.flex_direction, own.flex_wrap, own.block);
    (
      it.align_items,
      it.align_content,
      it.justify_content,
      it.safe,
    ) = (
      own.align_items.take(),
      own.align_content.take(),
      own.justify_content.take(),
      std::mem::take(&mut own.safe),
    );
    (it.contains, it.scroll_anchor, it.visibility) =
      (own.contains, own.scroll_anchor, own.visibility);
    let rtl = own.flow & (renderer::Flow::RTL_BLOCK | renderer::Flow::RTL_ITEMS);
    it.flow = rtl | (u8::from(rtl & renderer::Flow::RTL_BLOCK != 0) * renderer::Flow::RTL);
    (it.text, it.cursor, it.bounds) = (own.text.clone(), own.cursor, own.bounds.clone());
    (own.display, own.flex_direction, own.flex_wrap, own.block) = (
      renderer::Display::Flex,
      renderer::FlexDirection::Column,
      renderer::FlexWrap::NoWrap,
      true,
    );
    inner = inner.children(content).children(bars.take());
    el = el.children(decorations).child(inner).children(legend);
  }
  finish(
    &cx,
    &fr,
    el,
    drag,
    replaced,
    bars,
    cut_parts,
    reach,
    text_clip,
    carry.pseudo_origin,
  )
}
