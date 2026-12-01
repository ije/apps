use crate::css::properties::Display;
use crate::css::{
  properties::Prop, properties::Style, value::counter::counter_text, value::tokens::components,
};
use crate::dom::Document;
use crate::style::cascade::TreeWalk;
use crate::style::cascade::computed::{COUNTED, ComputedStyles, DISPLAY_NONE, ExtrasMap};
use rustc_hash::{FxHashMap, FxHashSet};
use std::rc::Rc;

pub(crate) fn list_item(style: &Style) -> bool {
  style.display() == Some(Display::ListItem)
}

fn container(tag: &str) -> bool {
  matches!(tag, "ol" | "ul" | "menu" | "dir")
}

// Whether a node changes or reads a counter, so that the lists around it count again when it joins, leaves or moves.
pub(crate) fn counts(node: &crate::dom::Node, style: &Style, flags: u16) -> bool {
  flags & COUNTED != 0 || list_item(style) || container(&node.tag)
}

// A counter: its interned name, its value, the node whose end drops it, and the parent of the node that made it.
type Counter = (u32, i64, usize, usize);
type Names = Rc<FxHashMap<Box<str>, u32>>;

const LIST_ITEM: u32 = 0;
// The number of the last marker of a list, which Chrome counts apart from `list-item`, and of a reversed list.
const ORDINAL: u32 = u32::MAX;
const REVERSED: u32 = u32::MAX - 1;
// The scope of a counter that a `::before` or `::after` makes for itself.
const PSEUDO: usize = usize::MAX - 1;

// What a pass numbered, so that the next pass can number again only around the nodes that changed.
#[derive(Clone, Default)]
pub(crate) struct Counting {
  names: Names,
  // The counters before and after each list and `counter-reset` element, with `start` and `reversed` of an `<ol>`.
  pub(crate) scopes: Rc<FxHashMap<usize, Rc<Scope>>>,
  // The `value` of each list item that has one.
  values: Rc<FxHashMap<usize, i64>>,
  trees: Rc<[usize]>,
}

pub(crate) struct Scope {
  entry: Vec<Counter>,
  exit: Vec<Counter>,
  list: (Option<i64>, bool),
}

fn intern(names: &mut Names, name: &str) -> u32 {
  if let Some(&id) = names.get(name) {
    return id;
  }
  let id = names.len() as u32;
  Rc::make_mut(names).insert(name.into(), id);
  id
}

fn integer(value: Option<&String>) -> Option<i64> {
  value.and_then(|value| value.parse().ok())
}

// Numbers the list items and counters. After a small change, a pass numbers again only from the nearest list or
// `counter-reset` element around each change, and numbers the whole tree only when the counters after that
// element changed.
pub(crate) fn number_lists(
  doc: &Document,
  walk: &TreeWalk,
  out: &mut ComputedStyles,
  previous: Option<&ComputedStyles>,
  fast: bool,
  dirty: Vec<(usize, usize)>,
  counters: bool,
) {
  let ComputedStyles {
    values: styles,
    flags: style_flags,
    extras,
    list_items,
    counting,
    numbered,
    pass,
    ..
  } = out;
  if let Some(previous) = previous {
    numbered.clone_from(&previous.numbered);
  }
  let last = previous
    .filter(|_| fast)
    .and_then(|previous| Some((previous, previous.counting.as_ref()?)));
  if !counters && last.is_none() {
    return;
  }
  let trees: Rc<[usize]> = walk.trees.iter().map(|tree| tree.0).collect();
  let mut left = Vec::new();
  let mut dirty: Vec<usize> = dirty
    .into_iter()
    .filter(|&(id, at)| {
      if at == usize::MAX {
        left.push(id);
      }
      at != usize::MAX && (id == usize::MAX || counts(&doc.nodes[id], &styles[id], style_flags[id]))
    })
    .map(|(_, at)| at)
    .collect();
  let mut state = match last {
    Some((previous, last)) if *last.trees == *trees => {
      list_items.clone_from(&previous.list_items);
      // Attributes like `start`, `reversed` and `value` can change without a new style.
      for id in doc.nodes.changed_since(previous.revision) {
        let node = &doc.nodes[id];
        let list = node.tag == "ol"
          && last.scopes.get(&id).is_some_and(|scope| {
            scope.list
              != (
                integer(node.attrs.get("start")),
                node.attrs.contains_key("reversed"),
              )
          });
        if list
          || list_item(&styles[id])
            && integer(node.attrs.get("value")) != last.values.get(&id).copied()
        {
          dirty.push(id);
        }
      }
      last.clone()
    }
    _ => {
      dirty = trees.to_vec();
      Counting {
        names: Rc::new(FxHashMap::from_iter([("list-item".into(), LIST_ITEM)])),
        trees: trees.clone(),
        ..Default::default()
      }
    }
  };
  for id in left {
    if list_items.contains_key(&id) {
      Rc::make_mut(list_items).remove(&id);
    }
    if state.scopes.contains_key(&id) {
      Rc::make_mut(&mut state.scopes).remove(&id);
    }
    if state.values.contains_key(&id) {
      Rc::make_mut(&mut state.values).remove(&id);
    }
  }
  // The nearest element around each change that a pass numbered from, or else its tree. Changes in hidden boxes
  // need no count.
  dirty.sort_unstable();
  dirty.dedup();
  let mut roots: Vec<usize> = dirty
    .into_iter()
    .filter_map(|id| {
      // A reversed list without `start` counts its items, so a change of its own items numbers from it.
      let (mut at, mut root, mut own) = (id, None, true);
      loop {
        if style_flags[at] & DISPLAY_NONE != 0 {
          return None;
        }
        if let Some(scope) = state.scopes.get(&at)
          && (root.is_none() || own && scope.list == (None, true))
        {
          root = Some(at);
        }
        own &= at == id || !container(&doc.nodes[at].tag);
        match doc.nodes[at].parent {
          Some(parent) => at = parent,
          None => return trees.contains(&at).then_some(root.unwrap_or(at)),
        }
      }
    })
    .collect();
  roots.sort_unstable();
  roots.dedup();
  let set: FxHashSet<usize> = roots.iter().copied().collect();
  roots.retain(|&root| {
    let mut at = doc.nodes[root].parent;
    while let Some(id) = at {
      if set.contains(&id) {
        return false;
      }
      at = doc.nodes[id].parent;
    }
    true
  });
  if roots.len() == trees.len() && roots.iter().all(|root| trees.contains(root)) {
    *list_items = Rc::default();
    state.scopes = Rc::default();
    state.values = Rc::default();
  }
  if !roots.is_empty() {
    let Counting {
      names,
      scopes,
      values,
      ..
    } = &mut state;
    let (scopes, values, list_items) = (
      Rc::make_mut(scopes),
      Rc::make_mut(values),
      Rc::make_mut(list_items),
    );
    fn list(value: Option<&str>, default: i64) -> Vec<(&str, i64)> {
      let parts = value.map_or_else(Vec::new, |value| components(value, ' '));
      let mut list: Vec<(&str, i64)> = Vec::new();
      for part in parts {
        match (part.parse::<i64>(), list.last_mut()) {
          (Ok(number), Some(last)) => last.1 = number,
          (Ok(_), None) => {}
          (Err(_), _) if part == "none" => {}
          (Err(_), _) => list.push((part, default)),
        }
      }
      list
    }
    // Like Chrome, the next siblings see a new counter only when the parent has no counter of that name.
    let make = |counters: &mut Vec<Counter>, name: u32, value: i64, own: usize, parent: usize| {
      if counters
        .iter()
        .any(|counter| counter.0 == name && counter.3 != parent)
      {
        counters.push((name, value, own, parent));
      } else {
        if let Some(at) = counters
          .iter()
          .rposition(|counter| counter.0 == name && counter.3 == parent)
        {
          counters.remove(at);
        }
        counters.push((name, value, parent, parent));
      }
    };
    // Like Chrome, a node resets, then increments, then sets its counters.
    let apply = |names: &mut Names,
                 counters: &mut Vec<Counter>,
                 style: &Style,
                 own: usize,
                 parent: usize,
                 implicit: Option<i64>| {
      let mut implicit = implicit;
      for (name, value) in list(style.get(Prop::COUNTER_RESET), 0) {
        let name = intern(names, name);
        // Like Chrome, a list item that resets `list-item` doesn't increment it too.
        if name == LIST_ITEM {
          implicit = None;
        }
        make(counters, name, value, own, parent);
      }
      let mut increments: Vec<(u32, i64)> = list(style.get(Prop::COUNTER_INCREMENT), 1)
        .into_iter()
        .map(|(name, step)| (intern(names, name), step))
        .collect();
      if let Some(step) = implicit.filter(|_| !increments.iter().any(|item| item.0 == LIST_ITEM)) {
        increments.push((LIST_ITEM, step));
      }
      for (name, step) in increments {
        match counters.iter_mut().rfind(|counter| counter.0 == name) {
          Some(counter) => counter.1 = counter.1.saturating_add(step),
          None => make(counters, name, step, own, parent),
        }
      }
      for (name, value) in list(style.get(Prop::COUNTER_SET), 0) {
        let name = intern(names, name);
        match counters.iter_mut().rfind(|counter| counter.0 == name) {
          Some(counter) => counter.1 = value,
          None => make(counters, name, value, own, parent),
        }
      }
    };
    let content = |names: &Names, counters: &[Counter], content: &str| -> Option<String> {
      if !content.contains("counter") {
        return None;
      }
      let parts: Vec<String> = components(content, ' ')
        .into_iter()
        .map(|part| {
          let Some((function, arguments)) = part
            .strip_suffix(')')
            .and_then(|part| part.split_once('('))
            .filter(|(function, _)| matches!(*function, "counter" | "counters"))
          else {
            return part.to_owned();
          };
          let arguments: Vec<&str> = components(arguments, ',')
            .into_iter()
            .map(str::trim)
            .collect();
          let name = names.get(arguments.first().copied().unwrap_or_default());
          let (separator, kind) = if function == "counters" {
            (
              arguments
                .get(1)
                .map(|value| value.trim_matches(['"', '\'']))
                .unwrap_or(""),
              arguments.get(2),
            )
          } else {
            ("", arguments.get(1))
          };
          let kind = kind.copied().unwrap_or("decimal");
          let values: Vec<i64> = counters
            .iter()
            .filter(|counter| Some(&counter.0) == name)
            .map(|counter| counter.1)
            .collect();
          let values = match (function, values.last()) {
            ("counter", Some(&last)) => vec![last],
            ("counter", None) => vec![0],
            _ if values.is_empty() => vec![0],
            _ => values,
          };
          serde_json::to_string(
            &values
              .into_iter()
              .map(|value| counter_text(kind, value))
              .collect::<Vec<_>>()
              .join(separator),
          )
          .unwrap_or_default()
        })
        .collect();
      Some(parts.join(" "))
    };
    // A node that got no new style in a fast pass still holds the text, so its declared value is in
    // `counting`. A new style drops that entry.
    let pseudo = |names: &mut Names,
                  extras: &mut ExtrasMap,
                  edited: &mut Vec<usize>,
                  counters: &mut Vec<Counter>,
                  id: usize,
                  side: usize| {
      let Some(own) = extras.get(id).and_then(|kept| kept.generated.clone()) else {
        return;
      };
      apply(names, counters, &own[side], PSEUDO, id, None);
      let kept = extras.get(id).unwrap();
      let declared = kept.counting[side].clone();
      let declared = declared.or_else(|| own[side].value(Prop::CONTENT).cloned());
      if let Some(text) = declared
        .as_deref()
        .and_then(|value| content(names, counters, value))
      {
        let numbered = own[side].get(Prop::CONTENT) != Some(&text);
        if numbered {
          edited.push(id);
        }
        if numbered || kept.counting[side] != declared {
          extras.edit(id, |kept| {
            kept.counting[side] = declared;
            if numbered {
              Rc::make_mut(kept.generated.as_mut().unwrap())[side].insert(Prop::CONTENT, text);
            }
          });
        }
      }
      counters.retain(|counter| counter.2 != PSEUDO);
    };
    let mut edited = Vec::new();
    // Numbers the nodes of `pending` from `counters`, and returns the counters after them. It stops after a child of
    // `stop` whose counters after it are the ones of the last count.
    let mut count = |scopes: &mut FxHashMap<usize, Rc<Scope>>,
                     mut pending: Vec<(usize, bool)>,
                     mut counters: Vec<Counter>,
                     stop: usize| {
      let mut sibling = None;
      while let Some((id, exit)) = pending.pop() {
        let node = &doc.nodes[id];
        let parent = node.parent.unwrap_or(usize::MAX);
        if exit {
          pseudo(names, extras, &mut edited, &mut counters, id, 1);
          counters.retain(|counter| counter.2 != id);
          if let Some(scope) = scopes.get_mut(&id).and_then(Rc::get_mut) {
            scope.exit.clone_from(&counters);
          }
          if parent == stop
            && sibling
              .take()
              .is_some_and(|old: Rc<Scope>| old.exit == counters)
          {
            break;
          }
          continue;
        }
        if style_flags[id] & DISPLAY_NONE != 0 || node.tag.starts_with('#') && node.parent.is_some()
        {
          continue;
        }
        let style = &styles[id];
        let ol = node.tag == "ol";
        if container(&node.tag) || style.contains(Prop::COUNTER_RESET) {
          // Like Chrome, only an `<ol>` takes `start` and `reversed`.
          let list = if ol {
            (
              integer(node.attrs.get("start")),
              node.attrs.contains_key("reversed"),
            )
          } else {
            (None, false)
          };
          let scope = Scope {
            entry: counters.clone(),
            exit: Vec::new(),
            list,
          };
          let old = scopes.insert(id, Rc::new(scope));
          if parent == stop {
            sibling = old;
          }
          if container(&node.tag) {
            // Like Chrome, the markers of a reversed list count down from its items, also those in other boxes in
            // it, and its `list-item` counter from `start`, or else from 0.
            let marker = match list {
              (None, true) => {
                let (mut items, mut stack) = (0, node.children.clone());
                while let Some(child) = stack.pop() {
                  let inner = &doc.nodes[child];
                  if style_flags[child] & DISPLAY_NONE != 0 || container(&inner.tag) {
                    continue;
                  }
                  items += i64::from(list_item(&styles[child]));
                  stack.extend(&inner.children);
                }
                items.saturating_add(1)
              }
              (start, true) => start.unwrap_or_default().saturating_add(1),
              (start, false) => start.unwrap_or(1).saturating_sub(1),
            };
            let first = match list {
              (start, true) => start.unwrap_or_default().saturating_add(1),
              _ => marker,
            };
            counters.push((if list.1 { REVERSED } else { ORDINAL }, marker, id, parent));
            // Like Chrome, lists reset `list-item` unless their `counter-reset` names it.
            if style
              .get(Prop::COUNTER_RESET)
              .is_none_or(|reset| !components(reset, ' ').contains(&"list-item"))
            {
              make(&mut counters, LIST_ITEM, first, id, parent);
            }
          }
        } else if !scopes.is_empty() {
          scopes.remove(&id);
        }
        let item = list_item(style);
        // Like Chrome, an item outside a list counts its markers in its parent.
        if item && !counters.iter().any(|counter| counter.0 >= REVERSED) {
          counters.push((ORDINAL, 0, parent, parent));
        }
        let reversed = item
          && counters
            .iter()
            .rfind(|counter| counter.0 >= REVERSED)
            .is_some_and(|ordinal| ordinal.0 == REVERSED);
        apply(
          names,
          &mut counters,
          style,
          id,
          parent,
          item.then_some(if reversed { -1 } else { 1 }),
        );
        if item {
          let value = integer(node.attrs.get("value"));
          if let Some(value) = value {
            values.insert(id, value);
          } else if !values.is_empty() {
            values.remove(&id);
          }
          // Like Chrome, a marker takes `value`, or else the `counter-set` of `list-item`. Else it adds the
          // `counter-increment` of `list-item`, with the `counter-reset` of `list-item` when there is one, to the
          // last marker of its list.
          let named = |prop, default| {
            let list = list(style.get(prop), default).into_iter();
            let mut list = list
              .filter(|item| item.0 == "list-item")
              .map(|item| item.1)
              .peekable();
            list.peek().is_some().then_some(list)
          };
          let explicit = value.or_else(|| named(Prop::COUNTER_SET, 0).and_then(Iterator::last));
          let step =
            named(Prop::COUNTER_INCREMENT, 1).map_or(if reversed { -1 } else { 1 }, |steps| {
              let reset = named(Prop::COUNTER_RESET, 0).and_then(Iterator::last);
              steps.fold(reset.unwrap_or_default(), i64::saturating_add)
            });
          if let Some(ordinal) = counters.iter_mut().rfind(|counter| counter.0 >= REVERSED) {
            ordinal.1 = explicit.unwrap_or(ordinal.1.saturating_add(step));
            list_items.insert(id, ordinal.1);
          }
        }
        pseudo(names, extras, &mut edited, &mut counters, id, 0);
        pending.push((id, true));
        pending.extend(node.children.iter().rev().map(|&child| (child, false)));
      }
      counters
    };
    for root in roots {
      let old = scopes.get(&root).cloned();
      let entry = old.as_ref().map_or_else(Vec::new, |old| old.entry.clone());
      let counters = count(scopes, vec![(root, false)], entry, usize::MAX);
      let Some(old) = old.filter(|old| old.exit != counters) else {
        continue;
      };
      // The counters that only the next siblings see change, so they number again too.
      let parent = doc.nodes[root].parent;
      let outer = |list: &[Counter]| {
        list
          .iter()
          .filter(|counter| Some(counter.2) != parent)
          .copied()
          .collect::<Vec<_>>()
      };
      if let Some(parent) = parent
        && outer(&old.exit) == outer(&counters)
      {
        let siblings = &doc.nodes[parent].children;
        let after = siblings
          .iter()
          .position(|&id| id == root)
          .map_or(0, |at| at + 1);
        let mut pending = vec![(parent, true)];
        pending.extend(siblings[after..].iter().rev().map(|&id| (id, false)));
        count(scopes, pending, counters, parent);
      } else {
        let mut tree = root;
        while let Some(parent) = doc.nodes[tree].parent {
          tree = parent;
        }
        count(scopes, vec![(tree, false)], Vec::new(), usize::MAX);
      }
    }
    if !edited.is_empty() {
      let pass = *pass;
      let since = previous.map_or(pass.saturating_sub(1), |previous| previous.pass);
      let log = Rc::make_mut(numbered);
      if previous.is_none() || log.1.len() + edited.len() > 1024 {
        *log = (since, edited);
      } else {
        log.1.extend(edited);
      }
    }
  }
  *counting = Some(state);
}
