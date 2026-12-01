use crate::style;
use renderer::{AlignItems, Pixels, px};

pub(crate) struct RowMetrics<'a> {
  runs: &'a [renderer::TextRun],
  ends: Vec<usize>,
  heights: &'a [(usize, style::LineHeight)],
  atoms: &'a [(usize, [f32; 3], Option<AlignItems>)],
  root: [f32; 2],
  system: &'a renderer::TextSystem,
  scale: f32,
  marked: bool,
}

fn inline(
  system: &renderer::TextSystem,
  font: renderer::FontId,
  size: Pixels,
  line: Option<f32>,
  scale: f32,
) -> [f32; 2] {
  let [ascent, descent, gap] = system.line_metrics(font, size * scale).map(f32::from);
  let line = line.unwrap_or(ascent + descent + gap);
  let above = ascent + ((line - ascent - descent) / 2.).floor();
  [above, line - above]
}

impl<'a> RowMetrics<'a> {
  pub(crate) fn new(
    runs: &'a [renderer::TextRun],
    heights: &'a [(usize, style::LineHeight)],
    atoms: &'a [(usize, [f32; 3], Option<AlignItems>)],
    strut: (renderer::FontId, Pixels, Pixels),
    system: &'a renderer::TextSystem,
    scale: f32,
  ) -> Self {
    Self {
      runs,
      ends: runs
        .iter()
        .scan(0, |end, run| {
          *end += run.len;
          Some(*end)
        })
        .collect(),
      heights,
      atoms,
      system,
      scale,
      root: inline(
        system,
        strut.0,
        strut.1,
        Some(f32::from(strut.2) * scale),
        scale,
      ),
      marked: runs.iter().any(|run| run.emphasis.is_some()),
    }
  }

  pub(crate) fn row(
    &self,
    glyphs: &[renderer::Glyph],
    font_size: Pixels,
    offset: usize,
    carry: &mut [f32; 2],
    last_row: bool,
  ) -> [Pixels; 2] {
    let Self {
      runs,
      ends: run_ends,
      heights,
      atoms,
      system,
      root,
      scale,
      marked,
    } = self;
    let (scale, root, marked) = (*scale, *root, *marked);
    let mut bounds = root;
    let mut marks = [0f32; 4];
    let mut edge = [0f32; 2];
    let mut tallest = 0;
    let mut last = None;
    for glyph in glyphs {
      let at = offset + glyph.index as usize;
      // Atoms are in text order.
      if let Some((_, [_, height, baseline], align)) = atoms
        .binary_search_by_key(&at, |(place, ..)| *place)
        .ok()
        .map(|atom| &atoms[atom])
      {
        if let Some(align @ (AlignItems::FlexStart | AlignItems::FlexEnd)) = align {
          let side = usize::from(*align == AlignItems::FlexEnd);
          let height = height * scale;
          if height > edge[tallest] {
            tallest = side;
          }
          edge[side] = edge[side].max(height);
          continue;
        }
        // Do not shift the row for fractional-pixel differences between a full-line baseline box
        // and the strut.
        let [above, below] = [baseline * scale, (height - baseline) * scale];
        bounds = [
          bounds[0].max(if above - root[0] < 1. { 0. } else { above }),
          bounds[1].max(if below - root[1] < 1. { 0. } else { below }),
        ];
        continue;
      }
      // Like Chrome, glyphs count only inside their em box, and an emphasis mark is half the font size beyond them.
      if marked && let Some(run) = runs.get(run_ends.partition_point(|&end| end <= at)) {
        let size = f32::from(run.font_size.unwrap_or(font_size)) * scale;
        let em = system.metrics(glyph.font).em_ascent;
        let line = system.line_metrics(glyph.font, px(size)).map(f32::from);
        let edges = [line[0].min(size * em), line[1].min(size * (1. - em))];
        let kept = &mut marks;
        for side in 0..2 {
          kept[side + 2] = kept[side + 2].max(edges[side].ceil());
        }
        if let Some(mark) = &run.emphasis {
          let side = usize::from(mark.under);
          kept[side] = kept[side].max((edges[side] + size / 2.).ceil());
        }
      }
      let kind = heights
        .get(heights.partition_point(|(end, _)| *end <= at))
        .map_or(style::LineHeight::Normal, |(_, kind)| *kind);
      let source =
        (kind != style::LineHeight::Normal).then(|| run_ends.partition_point(|&end| end <= at));
      if last == Some((glyph.font, glyph.size, kind, source)) {
        continue;
      }
      last = Some((glyph.font, glyph.size, kind, source));
      let styled = source.and_then(|index| runs.get(index));
      // Synthetic small capitals and adjusted sizes don't change the line.
      let size = styled.map_or(glyph.size, |run| run.font_size.unwrap_or(font_size));
      let [above, below] = inline(
        system,
        styled.map_or(glyph.font, |styled| system.face(&styled.font)),
        size,
        match kind {
          style::LineHeight::Normal => None,
          style::LineHeight::Scale(factor) => {
            Some((factor * f32::from(size) * scale * 64.).floor() / 64.)
          }
          style::LineHeight::Fixed(line) => Some((line * scale * 64.).round() / 64.),
        },
        scale,
      );
      bounds = [bounds[0].max(above), bounds[1].max(below)];
    }
    // The tallest edge-aligned box sets the row height before the opposite edge aligns.
    let [top, bottom] = edge;
    if tallest == 0 {
      bounds[1] = bounds[1].max(top - bounds[0]);
      bounds[0] = bounds[0].max(bottom - bounds[1]);
    } else {
      bounds[0] = bounds[0].max(bottom - bounds[1]);
      bounds[1] = bounds[1].max(top - bounds[0]);
    }
    if marked {
      let [over, under, top, bottom] = marks;
      let [above, below] = bounds;
      let [overflow, room] = *carry;
      let lift = (over - above).max(0.);
      bounds[0] += if overflow > 0. {
        lift + overflow - overflow.min((above - top).max(0.))
      } else {
        (lift - room).max(0.)
      };
      *carry = [(under - below).max(0.), (below - bottom).max(0.)];
      if last_row {
        bounds[1] += carry[0];
      }
    }
    [0, 1].map(|side| px((bounds[side] - root[side]).max(0.) / scale))
  }

  pub(crate) fn rows(&self, lines: &[renderer::TextLine], margin: f32) -> Vec<[Pixels; 2]> {
    let mut carry = [0., margin * self.scale];
    let mut offset = 0;
    let mut rows = Vec::new();
    for (at, line) in lines.iter().enumerate() {
      for row in 0..line.rows() {
        rows.push(self.row(
          &line.line.glyphs[line.row_glyphs(row)],
          line.line.font_size,
          offset,
          &mut carry,
          at + 1 == lines.len() && row + 1 == line.rows(),
        ));
      }
      offset += line.len() + 1;
    }
    rows
  }
}
