use super::super::{
  Build,
  query::{box_parent, href, page_direction},
};
use crate::css::{self, properties::Prop};
use crate::dom::Document;
use crate::render::effects;
use crate::style::{self, ComputedStyles};
use renderer::Color;
use std::rc::Rc;

pub(super) fn parent_style<'b>(
  doc: &Document,
  styles: &'b ComputedStyles,
  id: usize,
  prop: Prop,
) -> Option<&'b str> {
  box_parent(doc, styles, id).and_then(|parent| match (parent, prop) {
    (0, Prop::DIRECTION) => page_direction(doc, styles),
    _ => styles.values[parent].get(prop),
  })
}

pub(super) fn row_fill(doc: &Document, styles: &ComputedStyles, id: usize) -> Option<Color> {
  let fill = |node: usize| {
    styles.values[node]
      .get(Prop::BACKGROUND_COLOR)
      .and_then(css::value::color::paint)
      .filter(|color| color.a > 0.)
  };
  let mut table = None;
  for row in std::iter::successors(doc.nodes[id].parent, |&parent| doc.nodes[parent].parent) {
    if !(style::ROW..=style::FOOTER).contains(&style::role(styles, row)) {
      table = Some(row);
      break;
    }
    if let Some(fill) = fill(row) {
      return Some(fill);
    }
  }
  // Columns paint under the cells, after rows.
  let table = table?;
  let known = styles.columns.borrow().get(&table).cloned();
  let filled = known.unwrap_or_else(|| {
    // The columns of each `<col>` or group with a fill. Those of a `<col>` come before those of its group.
    let mut cols = Vec::new();
    let mut at = 0;
    for &group in &doc.nodes[table].children {
      if doc.nodes[group].tag != "colgroup" {
        continue;
      }
      let start = at;
      for &col in &doc.nodes[group].children {
        if doc.nodes[col].tag == "col" {
          let end = at + style::span(&doc.nodes[col], "span");
          cols.push((col, at..end));
          at = end;
        }
      }
      if at == start {
        at += style::span(&doc.nodes[group], "span");
      }
      cols.push((group, start..at));
    }
    cols.retain(|(node, _)| fill(*node).is_some());
    let mut filled = rustc_hash::FxHashMap::default();
    if !cols.is_empty() {
      // Rows have no box, so the cells of all rows are the children of their group here.
      let (mut slots, mut index, mut row) = (style::Slots::default(), 0, None);
      for group in std::iter::once(table).chain(doc.nodes[table].children.iter().copied()) {
        for &child in &doc.nodes[group].children {
          if style::role(styles, child) != style::CELL {
            continue;
          }
          let next = doc.nodes[child].parent;
          if row.replace(next).is_some_and(|row| row != next) {
            index += 1;
          }
          let span = |name| style::span(&doc.nodes[child], name);
          let column = slots.place(index, span("colspan"), span("rowspan"));
          if let Some((col, _)) = cols.iter().find(|(_, range)| range.contains(&column)) {
            filled.insert(child, *col);
          }
        }
        // A cell ends with its row group.
        slots = Default::default();
        row = None;
        index = 0;
      }
    }
    let filled = std::rc::Rc::new(filled);
    (styles.columns.borrow_mut()).insert(table, filled.clone());
    filled
  });
  filled.get(&id).copied().and_then(fill)
}

/// The padding at the start side of a box, and whether that is the right side.
pub(super) fn padding_start(styles: &ComputedStyles, parent: usize, width: f32) -> (f32, bool) {
  let style = &styles.values[parent];
  let rtl = style.get(Prop::DIRECTION) == Some("rtl");
  let padding = styles.lengths[parent].edges(style, css::properties::PADDING, width);
  (padding[if rtl { 1 } else { 3 }].max(0.), rtl)
}

pub(super) fn starts_line(build: &Build<'_>, id: usize) -> bool {
  let doc = build.doc;
  doc.nodes[id].parent.is_none_or(|parent| {
    let siblings = &doc.nodes[parent].children;
    let index = build
      .breaks
      .borrow_mut()
      .entry(parent)
      .or_insert_with(|| {
        siblings
          .iter()
          .enumerate()
          .map(|(index, &child)| (child, index))
          .collect()
      })
      .get(&id)
      .copied()
      .unwrap_or(0);
    siblings[..index]
      .iter()
      .rfind(|&&child| {
        let node = &doc.nodes[child];
        node.tag != "#comment" && !(node.tag == "#text" && node.text.trim_ascii().is_empty())
      })
      .is_none_or(|&child| doc.nodes[child].tag == "br")
  })
}

pub(super) fn backdrop(doc: &Document, styles: &ComputedStyles, id: usize) -> Option<(usize, u32)> {
  std::iter::successors(Some(id), |&node| doc.nodes[node].parent).find_map(|node| {
    let (ink, alpha) = css::value::color::color(styles.values[node].get(Prop::BACKGROUND_COLOR)?)?;
    (alpha >= 128).then_some((node, ink))
  })
}

pub(super) fn boxless(doc: &Document, id: usize) -> Option<(usize, bool)> {
  std::iter::successors(doc.nodes[id].parent, |&parent| doc.nodes[parent].parent)
    .take(2)
    .find(|&parent| doc.nodes[parent].tag == "select")
    .map(|select| {
      let attrs = &doc.nodes[select].attrs;
      (
        select,
        !attrs.contains_key("multiple")
          && !attrs
            .get("size")
            .is_some_and(|size| size.trim().parse::<u32>().is_ok_and(|size| size > 1)),
      )
    })
}

pub(super) fn content_editable(doc: &Document, id: usize) -> Option<usize> {
  std::iter::successors(Some(id), |&node| doc.nodes[node].parent)
    .find(|&node| doc.nodes[node].attrs.contains_key("contenteditable"))
}

pub(super) fn svg(
  build: &Build,
  id: usize,
  mut visit: impl FnMut(usize, Option<usize>),
) -> Option<u64> {
  use std::hash::{Hash, Hasher};
  let (doc, styles) = (build.doc, build.styles);
  let mut key = rustc_hash::FxHasher::default();
  let mut scope = None;
  let mut pending = vec![(id, false)];
  let mut visited = rustc_hash::FxHashSet::default();
  while let Some((node, outside)) = pending.pop() {
    if !visited.insert(node) {
      continue;
    }
    if outside {
      (
        node,
        doc.nodes.revision(node),
        Rc::as_ptr(&styles.values[node]),
      )
        .hash(&mut key);
    }
    let current = &doc.nodes[node];
    pending.extend(current.children.iter().map(|&child| (child, outside)));
    let target = if current.tag == "use"
      && let Some(name) = href(current)
    {
      let root = *scope.get_or_insert_with(|| {
        std::iter::successors(Some(id), |&node| doc.nodes[node].parent)
          .last()
          .unwrap_or(id)
      });
      let target = effects::index(build.ids, doc)
        .get(name)
        .and_then(|targets| {
          targets.iter().copied().find(|&target| {
            let mut ancestor = target;
            while let Some(parent) = doc.nodes[ancestor].parent {
              if parent == id {
                return false;
              }
              ancestor = parent;
            }
            ancestor == root
          })
        });
      (name, target).hash(&mut key);
      target.filter(|target| !visited.contains(target))
    } else {
      None
    };
    visit(node, target);
    if let Some(target) = target {
      pending.push((target, true));
    }
  }
  scope.map(|_| key.finish())
}

pub(super) const LOOK: u32 =
  crate::css::selector::HOVER | crate::css::selector::ACTIVE | crate::css::selector::FOCUS;
