use super::{
  Embedding, FontId, Hyphen, Hyphenation, Line, SOFT_HYPHEN, TextRun, Wrapping,
  breaks::breaks_beside,
};
use crate::{Pixels, px};
use rustc_hash::{FxBuildHasher, FxHashMap};
use std::{
  cell::{Cell, RefCell},
  collections::VecDeque,
  hash::{BuildHasher, Hash, Hasher},
  mem,
  rc::Rc,
};

#[derive(Clone, Copy, PartialEq, Hash)]
pub struct Span {
  pub len: usize,
  pub font: FontId,
  pub size: Pixels,
  pub letter_spacing: Pixels,
  pub word_spacing: Pixels,
  pub inset: [Pixels; 2],
  pub nowrap: bool,
}

const KEEP_FRAMES: usize = 60;
const BUDGET: usize = 4 << 20;

#[derive(Default)]
pub(super) struct Cache(RefCell<State>);

#[derive(Default)]
struct State {
  tick: u64,
  ends: VecDeque<u64>,
  bytes: usize,
  entries: FxHashMap<u64, Entry>,
}

struct Entry {
  font_size: Pixels,
  spans: Box<[Span]>,
  atom_scale: Pixels,
  shaping: Box<[Shaping]>,
  wrap: Option<Wrapping>,
  found: Found,
  base: Option<u64>,
  used: Cell<u64>,
  bytes: usize,
}

/// What shaping reads of a run besides its span: its direction, embeddings and hyphenation.
#[derive(PartialEq)]
struct Shaping {
  len: usize,
  rtl: bool,
  plaintext: bool,
  embedding: Option<Rc<Embedding>>,
  hyphenation: Option<Rc<Hyphenation>>,
  tab_size: f32,
}

fn plain(run: &TextRun) -> bool {
  !run.rtl && !run.plaintext && run.embedding.is_none() && run.hyphenation.is_none()
}

#[derive(Clone)]
pub(super) struct Found {
  pub text: Rc<str>,
  /// The shaped line, which the breaks are for.
  pub line: Rc<Line>,
  /// The line with its tabs at their stops, which paints.
  pub shown: Rc<Line>,
  pub breaks: Rc<[u32]>,
  pub hyphens: Option<Rc<[Hyphen]>>,
}

impl Cache {
  pub(super) fn clear(&self) {
    self.0.take();
  }

  pub(super) fn end_frame(&self) {
    let state = &mut *self.0.borrow_mut();
    let end = state.ends.back().copied().unwrap_or(0);
    let old = match state.ends.len() {
      KEEP_FRAMES => state.ends.pop_front().unwrap_or(0),
      _ => 0,
    };
    let mut freed = 0;
    state.entries.retain(|_, entry| {
      let kept = entry.used.get() > old;
      freed += if kept { 0 } else { entry.bytes };
      kept
    });
    state.bytes -= freed;
    if state.bytes > BUDGET {
      state.trim(BUDGET * 3 / 4, end);
    }
    state.ends.push_back(state.tick);
  }

  /// The shaped line of `text` and its hyphens, with its breaks for `wrap`. `pieces` are the runs of `spans`.
  pub(super) fn get(
    &self,
    system: &super::TextSystem,
    text: &str,
    font_size: Pixels,
    spans: &[Span],
    pieces: &[(usize, &TextRun)],
    wrap: Option<&Wrapping>,
  ) -> Found {
    let base = self.hash(system, text, font_size, spans, pieces);
    self.find(system, base, text, font_size, spans, pieces, wrap)
  }

  fn hash(
    &self,
    system: &super::TextSystem,
    text: &str,
    font_size: Pixels,
    spans: &[Span],
    pieces: &[(usize, &TextRun)],
  ) -> (u64, Pixels, bool) {
    let atom_scale = if spans.iter().any(|span| span.size == px(0.)) && text.contains('\u{fffc}') {
      px(system.scale.get().max(1.))
    } else {
      px(0.)
    };
    let shaped = text.contains('\t') || !pieces.iter().all(|(_, run)| plain(run));
    let mut hasher = FxBuildHasher.build_hasher();
    (text, font_size, spans, atom_scale.0.to_bits()).hash(&mut hasher);
    if shaped {
      for (len, run) in pieces {
        let marks = run.embedding.as_ref().map(|embedding| &embedding.marks);
        let tab_size = run.tab_size.to_bits();
        (
          len,
          run.rtl,
          run.plaintext,
          marks,
          &run.hyphenation,
          tab_size,
        )
          .hash(&mut hasher);
      }
    }
    (hasher.finish(), atom_scale, shaped)
  }

  #[allow(clippy::too_many_arguments)]
  fn find(
    &self,
    system: &super::TextSystem,
    (base, atom_scale, shaped): (u64, Pixels, bool),
    text: &str,
    font_size: Pixels,
    spans: &[Span],
    pieces: &[(usize, &TextRun)],
    wrap: Option<&Wrapping>,
  ) -> Found {
    let fonts = &system.fonts;
    let hash = wrap.map_or(base, |wrap| FxBuildHasher.hash_one((base, wrap)));
    {
      let state = &mut *self.0.borrow_mut();
      state.tick += 1;
      if let Some(entry) = state.entries.get(&hash)
        && *entry.found.text == *text
        && entry.atom_scale == atom_scale
        && entry.font_size == font_size
        && *entry.spans == *spans
        && entry.wrap.as_ref() == wrap
        && entry.shaping.len() == if shaped { pieces.len() } else { 0 }
        && (entry.shaping.iter().zip(pieces)).all(|(kept, &(len, run))| {
          kept.len == len
            && kept.rtl == run.rtl
            && kept.plaintext == run.plaintext
            && kept.embedding == run.embedding
            && kept.hyphenation == run.hyphenation
            && kept.tab_size == run.tab_size
        })
      {
        state.touch(entry);
        return entry.found.clone();
      }
    }
    let found = match wrap {
      Some(wrap) => {
        let key = (base, atom_scale, shaped);
        let found = self.find(system, key, text, font_size, spans, pieces, None);
        let mut end = 0;
        let nowrap: Vec<_> = spans
          .iter()
          .filter_map(|span| {
            let start = end;
            end += span.len;
            span.nowrap.then_some(start..end)
          })
          .collect();
        let hyphens = found.hyphens.as_deref().unwrap_or_default();
        let breaks = breaks_beside(&found.line, &found.text, wrap, &nowrap, hyphens, None);
        Found {
          breaks: breaks.into(),
          ..found
        }
      }
      None => {
        let hyphens = system.hyphens(text, pieces, font_size);
        let levels = super::bidi::levels(text, pieces);
        let mut line = match levels.as_deref() {
          Some(levels) => super::bidi::shape(fonts, text, font_size, spans, levels),
          None => fonts.shape(text, font_size, spans),
        };
        // Text with a font size of 0 takes no room, so its glyphs have no advance and no metrics.
        let mut end = 0;
        let zero: Vec<_> = spans
          .iter()
          .filter_map(|span| {
            let start = end;
            end += span.len as u32;
            (span.size == px(0.)).then_some(start..end)
          })
          .collect();
        let is_zero = |index| {
          zero
            .get(zero.partition_point(|range| range.end <= index))
            .is_some_and(|range| range.contains(&index))
        };
        if !zero.is_empty() {
          let mut removed = px(0.);
          for at in 0..line.glyphs.len() {
            let next = line.glyphs.get(at + 1).map_or(line.width, |glyph| glyph.x);
            let glyph = &mut line.glyphs[at];
            let advance = next - glyph.x;
            glyph.x -= removed;
            if is_zero(glyph.index) {
              removed += advance;
            }
          }
          line.width -= removed;
          (line.ascent, line.descent) = (px(0.), px(0.));
        }
        for span in spans {
          let metrics = fonts.metrics(span.font);
          line.ascent = line.ascent.max(span.size * metrics.ascent);
          line.descent = line.descent.max(span.size * -metrics.descent);
        }
        if spans.iter().any(|span| {
          span.letter_spacing != px(0.) || span.word_spacing != px(0.) || span.inset != [px(0.); 2]
        }) {
          space(&mut line, text, spans);
        }
        if atom_scale != px(0.) {
          // Chrome rounds the text advance between atomic boxes up to a physical layout unit.
          let units = atom_scale.0 * 64.;
          let round = |width: Pixels| px((width.0 * units).ceil() / units) - width;
          let mut start = Some(px(0.));
          let mut shift = px(0.);
          for glyph in &mut line.glyphs {
            if text[glyph.index as usize..].starts_with('\u{fffc}') && is_zero(glyph.index) {
              if let Some(start) = start.take() {
                shift += round(glyph.x - start);
              }
            } else {
              start.get_or_insert(glyph.x);
            }
            glyph.x += shift;
          }
          if let Some(start) = start {
            shift += round(line.width - start);
          }
          line.width += shift;
        }
        line.sort_check();
        let line = Rc::new(line);
        Found {
          text: text.into(),
          shown: match text.contains('\t') {
            true => system.tab_stops(&line, text, pieces, font_size),
            false => line.clone(),
          },
          line,
          breaks: Rc::default(),
          hyphens,
        }
      }
    };
    let base = wrap.map(|_| base);
    let lines = |line: &Line| {
      mem::size_of_val(&line.glyphs[..]) + line.levels.len() + mem::size_of_val(&line.rights[..])
    };
    let shared = match base {
      Some(_) => 0,
      None => {
        found.text.len()
          + lines(&found.line)
          + match Rc::ptr_eq(&found.line, &found.shown) {
            true => 0,
            false => lines(&found.shown),
          }
          + found.hyphens.as_deref().map_or(0, mem::size_of_val)
      }
    };
    let shaping: Box<[Shaping]> = match shaped {
      true => (pieces.iter())
        .map(|&(len, run)| Shaping {
          len,
          rtl: run.rtl,
          plaintext: run.plaintext,
          embedding: run.embedding.clone(),
          hyphenation: run.hyphenation.clone(),
          tab_size: run.tab_size,
        })
        .collect(),
      false => Box::default(),
    };
    let bytes = shared
      + mem::size_of::<Entry>()
      + mem::size_of_val(spans)
      + mem::size_of_val(&*shaping)
      + mem::size_of_val(&*found.breaks);
    let state = &mut *self.0.borrow_mut();
    let entry = Entry {
      font_size,
      atom_scale,
      spans: spans.into(),
      shaping,
      wrap: wrap.copied(),
      found: found.clone(),
      base,
      used: Cell::new(0),
      bytes,
    };
    state.touch(&entry);
    state.bytes += bytes;
    if let Some(old) = state.entries.insert(hash, entry) {
      state.bytes -= old.bytes;
    }
    // No frame sweeps the cache of a worker canvas, so a limit keeps it bounded.
    if state.bytes > 2 * BUDGET {
      state.trim(BUDGET, u64::MAX);
    }
    found
  }
}

impl State {
  fn touch(&self, entry: &Entry) {
    entry.used.set(self.tick);
    if let Some(base) = entry.base.and_then(|base| self.entries.get(&base)) {
      base.used.set(self.tick);
    }
  }

  fn trim(&mut self, bytes: usize, keep: u64) {
    let mut order: Vec<_> = (self.entries.iter())
      .filter(|(_, entry)| entry.used.get() <= keep)
      .map(|(&key, entry)| (entry.used.get(), entry.base.is_none(), key))
      .collect();
    order.sort_unstable();
    for (_, _, key) in order {
      if self.bytes <= bytes {
        break;
      }
      if let Some(entry) = self.entries.remove(&key) {
        self.bytes -= entry.bytes;
      }
    }
  }
}

fn space(line: &mut Line, text: &str, spans: &[Span]) {
  let ends: Vec<usize> = spans
    .iter()
    .scan(0, |end, span| {
      *end += span.len;
      Some(*end)
    })
    .collect();
  let span_at = |index: usize| {
    ends
      .partition_point(|&end| end <= index)
      .min(spans.len() - 1)
  };
  let after = |index: usize| {
    let span = &spans[span_at(index)];
    let space = matches!(text[index..].chars().next(), Some(' ' | '\u{a0}'));
    // Like Chrome, a soft hyphen takes no letter spacing.
    if text[index..].starts_with(SOFT_HYPHEN) {
      return px(0.);
    }
    span.letter_spacing + if space { span.word_spacing } else { px(0.) }
  };
  let mut shift = px(0.);
  let mut previous: Option<usize> = None;
  for glyph in &mut line.glyphs {
    let index = glyph.index as usize;
    if previous != Some(index) {
      match previous {
        None => shift += spans[span_at(index)].inset[0],
        Some(last) => {
          shift += after(last);
          let (from, to) = (span_at(last), span_at(index));
          if from != to {
            shift += spans[from].inset[1];
            shift += spans
              .get(from + 1..=to)
              .unwrap_or_default()
              .iter()
              .fold(px(0.), |sum, span| sum + span.inset[0]);
          }
        }
      }
    }
    previous = Some(index);
    glyph.x += shift;
  }
  if let Some(last) = previous {
    shift += spans[span_at(last)].inset[1];
    shift += after(last);
  }
  line.width += shift;
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::text::Glyph;

  #[test]
  fn spacing_and_insets_shift_following_glyphs() {
    let text = "ab cd";
    let mut line = Line {
      glyphs: (0..5)
        .map(|index| Glyph {
          x: px(index as f32 * 10.),
          y: px(0.),
          size: px(10.),
          font: 0,
          index,
          id: 0,
          emoji: false,
        })
        .collect(),
      width: px(50.),
      len: 5,
      ..Default::default()
    };
    let span = |len, inset| Span {
      len,
      font: 0,
      size: px(10.),
      letter_spacing: px(1.),
      word_spacing: px(4.),
      inset,
      nowrap: false,
    };
    space(
      &mut line,
      text,
      &[span(3, [px(2.), px(0.)]), span(2, [px(3.), px(5.)])],
    );
    let xs: Vec<f32> = line.glyphs.iter().map(|glyph| glyph.x.0).collect();
    assert_eq!(xs, [2., 13., 24., 42., 53.]);
    assert_eq!(line.width, px(69.));
  }

  #[test]
  fn unused_lines_leave_the_cache() {
    let text = crate::TextSystem::new();
    let cache = &text.cache;
    let font = text.face(&crate::Font::new("Helvetica"));
    let spans = [Span {
      len: 5,
      font,
      size: px(16.),
      letter_spacing: px(0.),
      word_spacing: px(0.),
      inset: [px(0.); 2],
      nowrap: false,
    }];
    let first = cache.get(&text, "hello", px(16.), &spans, &[], None).line;
    let again = cache.get(&text, "hello", px(16.), &spans, &[], None).line;
    assert!(Rc::ptr_eq(&first, &again));
    let wrap = Wrapping {
      width: Some(px(1.)),
      ..Default::default()
    };
    cache.get(&text, "hello", px(16.), &spans, &[], Some(&wrap));
    assert_eq!(cache.0.borrow().entries.len(), 2);
    for _ in 0..=KEEP_FRAMES {
      cache.end_frame();
    }
    assert!(cache.0.borrow().entries.is_empty());
    assert_eq!(cache.0.borrow().bytes, 0);
  }

  fn span(len: usize, font: FontId) -> [Span; 1] {
    [Span {
      len,
      font,
      size: px(16.),
      letter_spacing: px(0.),
      word_spacing: px(0.),
      inset: [px(0.); 2],
      nowrap: false,
    }]
  }

  #[test]
  fn wrapped_lines_count_only_their_own_bytes() {
    let text = crate::TextSystem::new();
    let cache = &text.cache;
    let word = "word ".repeat(2000);
    let spans = span(word.len(), text.face(&crate::Font::new("Helvetica")));
    cache.get(&text, &word, px(16.), &spans, &[], None);
    let line = cache.0.borrow().bytes;
    let wrap = Wrapping {
      width: Some(px(100.)),
      ..Default::default()
    };
    cache.get(&text, &word, px(16.), &spans, &[], Some(&wrap));
    let breaks = cache.0.borrow().bytes - line;
    assert!(line > word.len() && breaks < line / 2, "{line} {breaks}");
  }

  #[test]
  fn over_the_budget_the_least_recently_used_lines_leave() {
    let text = crate::TextSystem::new();
    let cache = &text.cache;
    let spans = span(4008, text.face(&crate::Font::new("Helvetica")));
    let get = |index: usize| {
      let line = format!("{}{index:08}", "x".repeat(4000));
      cache.get(&text, &line, px(16.), &spans, &[], None).line
    };
    // Each frame shapes 1.5 MB of new lines and the first line again.
    let count = (3 << 19) / cache_bytes(&text, &get(0));
    let first = get(0);
    for frame in 0..3 {
      for index in 1..count {
        get(frame * count + index);
      }
      get(0);
      cache.end_frame();
    }
    let state = cache.0.borrow();
    assert!(state.bytes <= BUDGET, "{}", state.bytes);
    drop(state);
    // The first line and the lines of the last two frames stay, the oldest lines left.
    let kept = |index: usize| {
      let line = format!("{}{index:08}", "x".repeat(4000));
      let key = cache.hash(&text, &line, px(16.), &spans, &[]).0;
      cache.0.borrow().entries.contains_key(&key)
    };
    assert!(Rc::ptr_eq(&first, &get(0)) && !kept(1));
    assert!(
      (count + 1..3 * count)
        .filter(|index| index % count != 0)
        .all(kept)
    );
  }

  fn cache_bytes(text: &crate::TextSystem, line: &Line) -> usize {
    let state = text.cache.0.borrow();
    (state.entries.values())
      .find(|entry| std::ptr::eq(&*entry.found.line, line))
      .map_or(1, |entry| entry.bytes)
  }

  #[test]
  fn a_cache_without_frames_stays_bounded() {
    let text = crate::TextSystem::new();
    let cache = &text.cache;
    let font = text.face(&crate::Font::new("Helvetica"));
    let word = "x".repeat(4096);
    let spans = [Span {
      len: word.len() + 8,
      font,
      size: px(16.),
      letter_spacing: px(0.),
      word_spacing: px(0.),
      inset: [px(0.); 2],
      nowrap: false,
    }];
    for index in 0..256 {
      cache.get(
        &text,
        &format!("{word}{index:08}"),
        px(16.),
        &spans,
        &[],
        None,
      );
      assert!(cache.0.borrow().bytes <= 2 * BUDGET);
    }
    // The newest lines stay.
    let newest = format!("{word}{:08}", 255);
    let line = cache.get(&text, &newest, px(16.), &spans, &[], None).line;
    assert!(Rc::strong_count(&line) > 1);
  }

  // Hyphens, levels and tab stops stay with the line, so the rows of such text break once.
  #[test]
  fn hyphenated_tabbed_and_mixed_lines_shape_and_break_once() {
    let text = crate::TextSystem::new();
    let wrap = Wrapping {
      width: Some(px(60.)),
      ..Default::default()
    };
    for (source, rtl) in [
      ("hy\u{ad}phen\u{ad}ated words", false),
      ("tab\tstops\tand more", false),
      ("abc \u{5d0}\u{5d1}\u{5d2} def", true),
    ] {
      let lines = || text.shape_text(source, px(16.), &[styled_run(source.len(), rtl)], &wrap);
      let (first, again) = (lines().remove(0), lines().remove(0));
      assert!(Rc::ptr_eq(first.logical(), again.logical()), "{source}");
      assert!(Rc::ptr_eq(&first.breaks, &again.breaks), "{source}");
      assert!(first.rows() > 1, "{source}");
    }
    let tabbed = text.shape_text(
      "a\tb",
      px(16.),
      &[styled_run(3, false)],
      &Wrapping::default(),
    );
    let plain = text.shape_text(
      "a b",
      px(16.),
      &[styled_run(3, false)],
      &Wrapping::default(),
    );
    assert!(tabbed[0].line.width > plain[0].line.width);
  }

  fn styled_run(len: usize, rtl: bool) -> crate::TextRun {
    crate::TextRun {
      rtl,
      tab_size: 8.,
      ..styled(len, 0)
    }
  }

  #[test]
  #[cfg(target_os = "macos")]
  fn lines_shape_once_per_window_until_fonts_change() {
    let text = crate::TextSystem::new();
    let window = text.for_window();
    let first = window.shape_line("cached", px(16.), &run(0));
    let again = window.shape_line("cached", px(16.), &run(0xff0000ff));
    assert!(Rc::ptr_eq(&first.line, &again.line));
    let bytes = std::fs::read("/System/Library/Fonts/Supplemental/Chalkduster.ttf").unwrap();
    text
      .add_font(bytes, "Chalkduster", Default::default(), 0)
      .unwrap();
    assert!(text.families().iter().any(|family| family == "Chalkduster"));
    let fresh = window.shape_line("cached", px(16.), &run(0));
    assert!(!Rc::ptr_eq(&first.line, &fresh.line));
    assert_eq!(first.line.width, fresh.line.width);
  }

  #[cfg(target_os = "macos")]
  fn run(color: u32) -> crate::TextRun {
    crate::TextRun {
      len: 6,
      color: crate::Color::hex(color),
      ..crate::TextRun::default()
    }
  }

  fn styled(len: usize, color: u32) -> crate::TextRun {
    crate::TextRun {
      len,
      color: crate::Color::hex(color),
      font: crate::Font::new("Helvetica"),
      ..crate::TextRun::default()
    }
  }

  #[test]
  fn runs_split_at_newlines_and_spans_split_where_paint_changes() {
    let text = crate::TextSystem::new();
    let runs = [
      styled(3, 0xff0000ff),
      styled(0, 0),
      styled(5, 0x0000ffff),
      styled(4, 0x0000ffff),
    ];
    let lines = text.shape_text("ab\ncdefg\nhi", px(16.), &runs, &Wrapping::default());
    let (red, blue) = (crate::Color::hex(0xff0000ff), crate::Color::hex(0x0000ffff));
    for (line, (source, look)) in
      lines
        .iter()
        .zip([("ab", (2, red)), ("cdefg", (5, blue)), ("hi", (2, blue))])
    {
      assert!(*line.text == *source && line.looks.len() == 1);
      assert!((line.looks[0].len, line.looks[0].color) == look);
    }
    // Spans split where paint changes, even at an empty run, so no ligature forms across.
    let pieces: Vec<_> = runs.iter().map(|run| (run.len, run)).collect();
    let spans = text.spans(&pieces, px(16.));
    assert!(spans.len() == 3 && spans[0].len == 3 && spans[2].len == 9);
    let wrapped = text.shape_text(
      "one two three four",
      px(16.),
      &[styled(18, 0)],
      &Wrapping {
        width: Some(px(40.)),
        max_lines: Some(2),
        ..Wrapping::default()
      },
    );
    let extent = wrapped[0].extent(px(20.));
    assert!(wrapped[0].rows() == 2 && extent.width == px(40.) && extent.height == px(40.));
    let clamp = |source: &str| {
      let wrapping = Wrapping {
        width: Some(px(1000.)),
        max_lines: Some(2),
        ..Wrapping::default()
      };
      let lines = text.shape_text(source, px(16.), &[styled(source.len(), 0)], &wrapping);
      lines.iter().map(|line| line.rows()).sum::<usize>()
    };
    assert!(clamp("a\nb\nc\nd") == 2 && clamp("a") == 1);
  }
}
