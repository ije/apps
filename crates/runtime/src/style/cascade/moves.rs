// Marks the nodes that a fast pass must style again because they moved, and unstyles the nodes that left the walk.
use crate::css::properties::{Style, Vars};
use crate::dom::{Document, SelectorCache};
use crate::style::Shadows;
use crate::style::cascade::computed::ComputedStyles;
use crate::style::cascade::counters::counts;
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
    // The lists around the elements that joined, left or moved count again when one of them counts. For a node that
    // joined or did not count before, the numbering checks it after the cascade. An element that left goes with
    // `usize::MAX`, so the numbering drops what it kept of it. Text and comments need no new count. Slots are parents
    // only in the composed walk, so all trees count then.
    if let Some(recount) = recount {
      let trees = walk.trees.iter().map(|tree| (usize::MAX, tree.0));
      match walk.walk.moved_since(old.serial) {
        Some(moved) => {
          let (mut shifted, mut left, mut counted) = (Vec::new(), Vec::new(), false);
          for &id in moved {
            let Some(node) = doc
              .nodes
              .get(id as usize)
              .filter(|node| !node.tag.starts_with('#'))
            else {
              continue;
            };
            let old = (&out.values[id as usize], out.flags[id as usize]);
            if !walk.walk.contains(id as usize) {
              counted |= counts(node, old.0, old.1);
              left.push(id);
              recount.push((id as usize, usize::MAX));
            } else if Rc::ptr_eq(old.0, unstyled) {
              recount.extend(node.parent.map(|parent| (id as usize, parent)));
            } else {
              counted |= counts(node, old.0, old.1);
              shifted.push(id);
            }
          }
          // A moved node can have moved with its parent, so all old parents count when one node counted.
          for &id in &shifted {
            let parent = doc.nodes[id as usize].parent;
            recount.extend(
              parent.map(|parent| (if counted { usize::MAX } else { id as usize }, parent)),
            );
          }
          let placed: FxHashSet<u32> = if counted {
            shifted.into_iter().chain(left).collect()
          } else {
            FxHashSet::default()
          };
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
