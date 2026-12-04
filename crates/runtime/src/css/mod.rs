//! CSS syntax and values: stylesheets, declarations, properties, value grammar and selectors. It knows no
//! document, so the DOM and the style pass both build on it.

pub mod properties;
pub(crate) mod selector;
pub(crate) mod sheet;
pub mod value;

// A memo of at most `2 * N` entries. When the new half is full it becomes the old half, and a hit in the old
// half moves back, so entries in use stay while others leave.
pub(crate) struct Memo<K, V, const N: usize> {
  new: rustc_hash::FxHashMap<K, V>,
  old: rustc_hash::FxHashMap<K, V>,
}

impl<K, V, const N: usize> Default for Memo<K, V, N> {
  fn default() -> Self {
    Self {
      new: Default::default(),
      old: Default::default(),
    }
  }
}

impl<K: Eq + std::hash::Hash, V, const N: usize> Memo<K, V, N> {
  pub(crate) fn get<Q>(&mut self, key: &Q) -> Option<&V>
  where
    K: std::borrow::Borrow<Q>,
    Q: Eq + std::hash::Hash + ?Sized,
  {
    if !self.new.contains_key(key) {
      let (key, value) = self.old.remove_entry(key)?;
      self.insert(key, value);
    }
    self.new.get(key)
  }

  pub(crate) fn insert(&mut self, key: K, value: V) {
    if self.new.len() >= N {
      self.old = std::mem::take(&mut self.new);
    }
    self.new.insert(key, value);
  }
}

#[test]
fn memo_keeps_entries_in_use() {
  let mut memo = Memo::<u32, u32, 2>::default();
  memo.insert(1, 1);
  memo.insert(2, 2);
  memo.insert(3, 3);
  assert_eq!(memo.get(&1), Some(&1));
  memo.insert(4, 4);
  memo.insert(5, 5);
  assert_eq!(memo.get(&1), Some(&1));
  assert_eq!(memo.get(&2), None);
}
