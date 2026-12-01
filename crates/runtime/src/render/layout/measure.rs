use crate::dom::Document;
use crate::style::ComputedStyles;

#[derive(Default)]
pub(crate) struct Measurements {
  pub(crate) texts:
    rustc_hash::FxHashMap<usize, Option<std::rc::Rc<crate::render::inline::InlineText>>>,
  // The text nodes in runs of more than one in flex and grid containers: `None` for a later node, which the
  // first builds, and for the first, whether the run has text other than white space.
  pub(crate) joined: rustc_hash::FxHashMap<usize, Option<bool>>,
  // The boxes with `content-visibility: auto`, true while they are near the view and show their contents.
  pub(crate) shown: rustc_hash::FxHashMap<usize, bool>,
  // For `contain-intrinsic-size: auto`: the last content size of a box that showed its contents, and whether it
  // skipped them at its last build.
  pub(crate) remembered: rustc_hash::FxHashMap<usize, (Option<[f32; 2]>, bool)>,
  // Boxes that show their contents until the next frame, because a script reads the geometry of a node in them.
  pub(crate) forced: rustc_hash::FxHashSet<usize>,
  // Boxes that start or stop to skip their contents, which the next build builds again.
  pub(crate) waking: Vec<usize>,
}

impl Measurements {
  /// Like Chrome, each run of text nodes and `<br>` elements in a flex or grid container is one anonymous item. Its
  /// first text node, or else its first `<br>`, builds it with the text of all.
  pub(crate) fn note_runs(&mut self, doc: &Document, styles: &ComputedStyles, children: &[usize]) {
    let tag = |node: usize| doc.nodes[node].tag.as_str();
    let mut at = 0;
    while at < children.len() {
      if !matches!(tag(children[at]), "#text" | "br") {
        at += 1;
        continue;
      }
      let end = at
        + children[at..]
          .iter()
          .take_while(|&&node| matches!(tag(node), "#text" | "#comment" | "br"))
          .count();
      let run: Vec<usize> = children[at..end]
        .iter()
        .copied()
        .filter(|&node| tag(node) != "#comment")
        .collect();
      // A run of only `<br>` elements is an item too, which its first one builds.
      match (run.iter().find(|&&node| tag(node) == "#text")).or(run.first()) {
        Some(&first) if run.len() > 1 => {
          let text = run
            .iter()
            .any(|&node| tag(node) == "br" || !doc.nodes[node].text.trim_ascii().is_empty());
          self.joined.insert(first, Some(text));
          self.joined.extend(
            run
              .iter()
              .filter(|&&node| node != first)
              .map(|&node| (node, None)),
          );
          self.texts.insert(
            first,
            crate::render::inline::inline_text(doc, styles, first, &run, &[], [true; 2])
              .map(std::rc::Rc::new),
          );
        }
        _ => {
          for node in &run {
            self.joined.remove(node);
          }
        }
      }
      at = end;
    }
  }

  /// Whether a text or `<br>` child of a flex or grid container makes an item: not for a later node of a run, and for
  /// white space only with `preserve` or other text in its run.
  pub(crate) fn text_item(&self, doc: &Document, child: usize, preserve: bool) -> bool {
    let blank = doc.nodes[child].tag == "#text" && doc.nodes[child].text.trim_ascii().is_empty();
    match self.joined.get(&child) {
      Some(None) => false,
      Some(&Some(text)) => text || preserve || !blank,
      None => preserve || !blank,
    }
  }
}
