// Marks the nodes that a fast pass must style again because they moved, and unstyles the nodes that left the walk.
use crate::css::properties::{Style, Vars};
use crate::dom::{Document, SelectorCache};
use crate::style::Shadows;
use crate::style::cascade::computed::{COUNTED, ComputedStyles};
use crate::style::cascade::counters::list_item;
use crate::style::cascade::{Styled, TreeWalk};
use rustc_hash::FxHashSet;
use std::rc::Rc;
// The entries of old walks that tests saw scanned for old parents.
#[cfg(test)]
thread_local! {
  pub(crate) static SCANNED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mark_moves(
  doc: &Document,
  walk: &TreeWalk,
  shadows: &Shadows,
  styled: Option<&Styled>,
  matches: &mut SelectorCache,
  out: &mut ComputedStyles,
  changed: &mut Vec<u64>,
  recount: Option<&mut Vec<(usize, usize)>>,
  (unstyled, empty): (&Rc<Style>, &Vars),
) {
  let order = walk.walk.order();
  if changed.len() < doc.nodes.len() {
    changed.resize(doc.nodes.len(), 0);
  }
  if let Some(old) = styled.filter(|old| !walk.walk.holds(&old.nodes)) {
    // The new parent of an element that joined numbers again when the element counts, which the numbering checks
    // after the cascade. An element that left goes with `usize::MAX`, so the numbering drops what it kept of it. The old parents of the elements that left and counted, or moved, number again too. Text and
    // comments need no new count. Slots are parents only in the composed walk, so all trees count then.
    if let Some(recount) = recount {
      let trees = walk.trees.iter().map(|tree| (usize::MAX, tree.0));
      match walk.walk.moved_since(old.serial) {
        Some(moved) => {
          let (mut placed, mut left, mut counted) = (FxHashSet::default(), Vec::new(), false);
          for &id in moved {
            let Some(node) = doc
              .nodes
              .get(id as usize)
              .filter(|node| !node.tag.starts_with('#'))
            else {
              continue;
            };
            if !walk.walk.contains(id as usize) {
              counted |=
                out.flags[id as usize] & COUNTED != 0 || list_item(&out.values[id as usize]);
              left.push(id);
              recount.push((id as usize, usize::MAX));
            } else if Rc::ptr_eq(&out.values[id as usize], unstyled) {
              recount.extend(node.parent.map(|parent| (id as usize, parent)));
            } else {
              recount.extend(node.parent.map(|parent| (usize::MAX, parent)));
              placed.insert(id);
            }
          }
          if counted {
            placed.extend(left);
          }
          if placed.len() > 64 {
            recount.extend(trees);
          } else if !placed.is_empty() {
            #[cfg(test)]
            SCANNED.with(|scanned| scanned.set(scanned.get() + old.nodes.len()));
            for &(id, parent) in old.nodes.iter() {
              if parent != u32::MAX && placed.contains(&id) {
                if doc.nodes[parent as usize].tag == "slot" {
                  recount.extend(trees.clone());
                }
                recount.push((usize::MAX, parent as usize));
              }
            }
          }
        }
        None => recount.extend(trees),
      }
    }
    const GONE: u32 = u32::MAX - 1;
    const KEPT: u32 = u32::MAX - 2;
    let root = |tree: &[u32], trees: &[(usize, usize)], id: usize| {
      tree
        .get(id)
        .and_then(|&index| trees.get(index as usize))
        .map(|tree| tree.0)
    };
    // With the same shadow trees, only the nodes that a patched walk touched can have another place or tree.
    let touched = walk
      .walk
      .since(old.serial)
      .filter(|_| *old.trees == *walk.trees);
    let mut placed = Vec::new();
    if touched.is_none() || cfg!(debug_assertions) {
      placed.resize(doc.nodes.len(), GONE);
      for &(id, up) in old.nodes.iter() {
        if let Some(slot) = placed.get_mut(id as usize) {
          *slot = up;
        }
      }
    }
    match touched {
      Some(touched) => {
        // A node with another parent is dirty by its snapshot. A node that joins has no style. The
        // children of a host and shadow roots can have another walk parent with the same parent.
        let shadowed = walk.trees.len() > 1;
        for &id in touched {
          let id = id as usize;
          if !walk.walk.contains(id) {
            out.leave(id, unstyled, empty);
            continue;
          }
          if Rc::ptr_eq(&out.values[id], unstyled)
            || shadowed
              && (doc.nodes[id]
                .parent
                .map_or(id != 0, |parent| shadows.roots.contains_key(&parent))
                || root(&old.tree, &old.trees, id) != root(&walk.tree, &walk.trees, id))
          {
            matches.touch(id);
            if let Some(&host) = shadows.hosts.get(&id) {
              matches.touch(host);
            }
          }
        }
        #[cfg(debug_assertions)]
        for (nodes, kept) in [(order, true), (&old.nodes[..], false)] {
          for &(id, up) in nodes {
            let slot = &mut placed[id as usize];
            assert!(
              *slot == if kept { up } else { KEPT } || touched.contains(&id),
              "node {id} moved outside the patched walk"
            );
            assert!(
              !kept || *slot == up || matches.is_dirty(id as usize),
              "node {id} moved without a dirty mark"
            );
            assert!(
              !kept
                || walk.trees.len() == 1
                || root(&old.tree, &old.trees, id as usize)
                  == root(&walk.tree, &walk.trees, id as usize)
                || matches.is_dirty(id as usize),
              "node {id} changed its tree without a dirty mark"
            );
            *slot = if kept { KEPT } else { *slot };
          }
        }
      }
      None => {
        for &(id, up) in order {
          let id = id as usize;
          if placed[id] != up
            || root(&old.tree, &old.trees, id) != root(&walk.tree, &walk.trees, id)
          {
            matches.touch(id);
            if let Some(&host) = shadows.hosts.get(&id) {
              matches.touch(host);
            }
          }
          placed[id] = KEPT;
        }
        for &(id, _) in old.nodes.iter() {
          let id = id as usize;
          if placed.get(id).is_some_and(|&slot| slot != KEPT) {
            out.leave(id, unstyled, empty);
          }
        }
      }
    }
  }
}
