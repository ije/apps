pub mod canvas;
pub mod image;
pub mod resvg;
pub mod svg;

use std::{collections::HashMap, rc::Rc, sync::Arc};
use tiny_skia as skia;

pub const RASTER_MAX: u32 = 4096;
// A new buffer costs page faults, about 0.5 ms at 1080p, so `spare` is used when it has the right size.
pub(crate) fn render_image(pixels: &skia::Pixmap, spare: Vec<u8>) -> Arc<renderer::RenderImage> {
  render_changed(pixels, spare, [0, 0, pixels.width(), pixels.height()])
}

// Like `render_image`, where `spare` holds the pixels of the last image, so only `changed` (left, top, right and
// bottom) is copied into it.
pub(crate) fn render_changed(
  pixels: &skia::Pixmap,
  spare: Vec<u8>,
  changed: [u32; 4],
) -> Arc<renderer::RenderImage> {
  let width = pixels.width() as usize;
  let (mut bytes, [left, top, right, bottom]) = match spare.len() == pixels.data().len() {
    true => (spare, changed.map(|side| side as usize)),
    false => (
      vec![0; pixels.data().len()],
      [0, 0, width, pixels.height() as usize],
    ),
  };
  for y in (top..bottom).filter(|_| left < right) {
    let row = (y * width + left) * 4..(y * width + right) * 4;
    for (out, &[r, g, b, a]) in bytes[row.clone()]
      .as_chunks_mut::<4>()
      .0
      .iter_mut()
      .zip(pixels.data()[row].as_chunks::<4>().0)
    {
      *out = [b, g, r, a];
    }
  }
  Arc::new(renderer::RenderImage::new_premultiplied(
    pixels.width(),
    pixels.height(),
    bytes,
  ))
}

pub(crate) fn pixmap(image: &renderer::RenderImage) -> Option<skia::Pixmap> {
  let size = image.size();
  let mut pixels = skia::Pixmap::new(size.width as u32, size.height as u32)?;
  let source = image.bytes().as_chunks::<4>().0;
  if image.is_premultiplied() {
    for (out, &[b, g, r, a]) in pixels
      .data_mut()
      .as_chunks_mut::<4>()
      .0
      .iter_mut()
      .zip(source)
    {
      *out = [r, g, b, a];
    }
  } else {
    for (out, pixel) in pixels.pixels_mut().iter_mut().zip(source) {
      *out = skia::ColorU8::from_rgba(pixel[2], pixel[1], pixel[0], pixel[3]).premultiply();
    }
  }
  Some(pixels)
}

pub(crate) type SvgBoxes = (
  Rc<str>,
  Vec<(String, usize)>,
  [f32; 2],
  Vec<(usize, [f32; 4], [f32; 4])>,
  [f32; 4],
  [f32; 4],
  [f32; 4],
);

// The mask of a box, 0, or of its `::before` or `::after`, 1 and 2: its inputs and its image.
pub(crate) type Mask = (Inputs, Option<Arc<renderer::RenderImage>>);

// What made a raster, so a paint with the same inputs keeps it: the style values or the source, and the numbers of
// the paint, which unused slots fill with 0.
#[derive(Clone, Default, PartialEq, Hash)]
pub(crate) struct Inputs {
  pub(crate) text: Rc<str>,
  bits: [u32; 24],
}

impl Inputs {
  pub(crate) fn new(text: Rc<str>, numbers: impl IntoIterator<Item = f32>) -> Self {
    let mut bits = [0; 24];
    let mut numbers = numbers.into_iter();
    for (slot, number) in bits.iter_mut().zip(&mut numbers) {
      *slot = number.to_bits();
    }
    debug_assert!(numbers.next().is_none(), "too many raster inputs");
    Self { text, bits }
  }
}

// The size of a box and the units that its lengths resolve with.
pub(crate) fn sized(
  size: [f32; 2],
  units: &crate::css::value::units::Lengths,
) -> impl Iterator<Item = f32> {
  let [font, root] =
    [units.font, units.root].map(|font| [font.em, font.ch, font.ex, font.cap, font.ic, font.lh]);
  (size.into_iter())
    .chain(font)
    .chain(root)
    .chain(units.viewport)
    .chain(units.container.unwrap_or([f32::NAN; 2]))
}

#[derive(Default)]
pub struct Rasters {
  pub(in crate::render) svg_boxes: rustc_hash::FxHashMap<usize, SvgBoxes>,
  // The parsed source of each SVG raster, kept with it.
  pub(in crate::render) svg_trees: rustc_hash::FxHashMap<usize, (Rc<str>, usvg::Tree)>,
  pub(in crate::render) masks: rustc_hash::FxHashMap<(usize, u8), Mask>,
  pub(in crate::render) svgs: rustc_hash::FxHashMap<usize, (Rc<str>, Arc<renderer::RenderImage>)>,
  pub(in crate::render) svg_cache:
    HashMap<Rc<str>, (svg::SvgGeometry, Vec<Arc<renderer::RenderImage>>)>,
  pub(in crate::render) backgrounds: HashMap<(usize, usize), (Inputs, Arc<renderer::RenderImage>)>,
  pub(in crate::render) bitmaps: HashMap<String, Arc<renderer::RenderImage>>,
  // The decoded source of each background layer, kept while the layer keeps its raster, so `retire` keeps it.
  pub(in crate::render) layer_sources: HashMap<(usize, usize), Arc<renderer::RenderImage>>,
  // The ramps of gradients that new boxes can share, by their inputs.
  pub(in crate::render) gradients: Vec<(Inputs, Arc<renderer::RenderImage>, renderer::Gradient)>,
}

impl Rasters {
  // The boxes of the elements of an inline `<svg>`.
  pub(crate) fn svg_boxes(&self, id: usize) -> Option<&SvgBoxes> {
    self.svg_boxes.get(&id)
  }

  pub(crate) fn forget(&mut self, id: usize, retired: &mut Vec<Arc<renderer::RenderImage>>) {
    retired.extend(
      self
        .svgs
        .remove(&id)
        .map(|(_, image)| image)
        .filter(|image| Arc::strong_count(image) == 1),
    );
    for slot in 0..3 {
      retired.extend(
        self
          .masks
          .remove(&(id, slot))
          .and_then(|(_, image)| image)
          .filter(|image| Arc::strong_count(image) == 1),
      );
    }
    self.svg_boxes.remove(&id);
    self.svg_trees.remove(&id);
  }

  pub(crate) fn forget_all(
    &mut self,
    gone: &rustc_hash::FxHashSet<usize>,
    retired: &mut Vec<Arc<renderer::RenderImage>>,
  ) {
    self.backgrounds.retain(|(node, _), (_, image)| {
      let keep = !gone.contains(node);
      if !keep && Arc::strong_count(image) == 1 {
        retired.push(image.clone());
      }
      keep
    });
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn removed_backgrounds_retire_only_images_that_no_box_shares() {
    let image = || Arc::new(renderer::RenderImage::new_premultiplied(1, 1, vec![0; 4]));
    let (shared, own) = (image(), image());
    let mut rasters = Rasters::default();
    rasters
      .backgrounds
      .insert((1, 0), (Inputs::default(), shared.clone()));
    rasters
      .backgrounds
      .insert((1, 1), (Inputs::default(), own.clone()));
    rasters
      .backgrounds
      .insert((2, 0), (Inputs::default(), shared.clone()));
    drop(own);
    let mut retired = Vec::new();
    rasters.forget_all(&[1].into_iter().collect(), &mut retired);
    assert_eq!(rasters.backgrounds.len(), 1);
    assert_eq!(retired.len(), 1);
    assert!(!Arc::ptr_eq(&retired[0], &shared));
  }
}
