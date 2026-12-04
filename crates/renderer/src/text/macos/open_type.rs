use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_text::{
  CTFont, CTFontDescriptor, CTFontTableOptions, kCTFontFeatureSelectorIdentifierKey,
  kCTFontFeatureSettingsAttribute, kCTFontFeatureTypeIdentifierKey, kCTFontFeatureTypeSelectorsKey,
  kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue, kCTFontVariationAttribute,
};
use std::ptr;

pub(super) const WGHT: u32 = u32::from_be_bytes(*b"wght");
pub(super) const WDTH: u32 = u32::from_be_bytes(*b"wdth");
pub(super) const OPSZ: u32 = u32::from_be_bytes(*b"opsz");

fn descriptor(key: &CFString, value: &CFType) -> CFRetained<CTFontDescriptor> {
  let attributes = CFDictionary::<CFString, CFType>::from_slices(&[key], &[value]);
  // SAFETY: the dictionary holds a valid font attribute.
  unsafe { CTFontDescriptor::with_attributes(attributes.as_opaque()) }
}

pub(super) fn with_features(font: &CTFont, features: &[(String, u32)]) -> CFRetained<CTFont> {
  let settings: Vec<_> = features
    .iter()
    .map(|(tag, value)| {
      let (tag, value) = (CFString::from_str(tag), CFNumber::new_i32(*value as i32));
      // SAFETY: the keys are CoreText constants.
      let keys = unsafe { [kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue] };
      CFDictionary::<CFString, CFType>::from_slices(&keys, &[&tag, &value])
    })
    // CoreText doesn't map the tag to the small capitals of the oldest fonts.
    .chain(features.iter().filter(|(tag, _)| tag == "smcp").map(|_| {
      let three = CFNumber::new_i32(3);
      // SAFETY: the keys are CoreText constants.
      let keys = unsafe {
        [
          kCTFontFeatureTypeIdentifierKey,
          kCTFontFeatureSelectorIdentifierKey,
        ]
      };
      CFDictionary::<CFString, CFType>::from_slices(&keys, &[&three, &three])
    }))
    .collect();
  let settings = CFArray::from_retained_objects(&settings);
  // SAFETY: a size of 0 keeps the font's size, and the descriptor only adds feature settings.
  unsafe {
    let attributes = descriptor(kCTFontFeatureSettingsAttribute, &settings);
    font.copy_with_attributes(0., ptr::null(), Some(&attributes))
  }
}

pub(super) fn with_variations(font: &CTFont, axes: &[(u32, f32)]) -> CFRetained<CTFont> {
  let keys: Vec<_> = axes
    .iter()
    .map(|&(tag, _)| CFNumber::new_i64(tag.into()))
    .collect();
  let values: Vec<_> = axes
    .iter()
    .map(|&(_, value)| CFNumber::new_f64(value.into()))
    .collect();
  let variation = CFDictionary::<CFNumber, CFNumber>::from_slices(
    &keys.iter().map(|key| &**key).collect::<Vec<_>>(),
    &values.iter().map(|value| &**value).collect::<Vec<_>>(),
  );
  // SAFETY: the variation dictionary maps axis identifiers to values, as CoreText expects.
  unsafe {
    let attributes = descriptor(kCTFontVariationAttribute, &variation);
    font.copy_with_attributes(font.size(), ptr::null(), Some(&attributes))
  }
}

/// Tag, minimum, default and maximum of each variation axis, from `fvar`. `CTFontCopyVariationAxes()` also
/// reads the localized axis names, which costs about a millisecond for each face.
pub(super) fn axes(font: &CTFont) -> Vec<(u32, [f32; 3])> {
  let tag = u32::from_be_bytes(*b"fvar");
  // SAFETY: the table is copied out of the font.
  let Some(table) = (unsafe { font.table(tag, CTFontTableOptions::NoOptions) }) else {
    return Vec::new();
  };
  let bytes = table.to_vec();
  let u16_at =
    |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize);
  let u32_at = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
  let (Some(offset), Some(count), Some(size)) = (u16_at(4), u16_at(8), u16_at(10)) else {
    return Vec::new();
  };
  (0..count)
    .map_while(|index| {
      let at = offset + index * size;
      let fixed = |field: usize| Some(u32_at(at + 4 * field)? as i32 as f32 / 65536.);
      Some((u32_at(at)?, [fixed(1)?, fixed(2)?, fixed(3)?]))
    })
    .collect()
}

/// The axis values that the font sets.
pub(super) fn variation(font: &CTFont) -> Vec<(u32, f32)> {
  // SAFETY: CoreText returns a dictionary of numbers or nothing.
  let Some(variation) = (unsafe { font.variation() }) else {
    return Vec::new();
  };
  let variation = unsafe { variation.cast_unchecked::<CFNumber, CFNumber>() };
  let (keys, values) = variation.to_vecs();
  keys
    .iter()
    .zip(&values)
    .filter_map(|(tag, value)| Some((u32::try_from(tag.as_i64()?).ok()?, value.as_f32()?)))
    .collect()
}

/// The tags of the AAT small capitals of a font.
pub(super) fn small_caps(font: &CTFont) -> Vec<[u8; 4]> {
  // SAFETY: CoreText returns an array of dictionaries for features, with an array of dictionaries of selectors.
  let Some(features) = (unsafe { font.features() }) else {
    return Vec::new();
  };
  let features = unsafe { features.cast_unchecked::<CFDictionary<CFString, CFType>>() };
  // SAFETY: the keys are CoreText constants.
  let keys = unsafe {
    [
      kCTFontFeatureTypeIdentifierKey,
      kCTFontFeatureSelectorIdentifierKey,
    ]
  };
  let mut tags = Vec::new();
  for feature in features.iter() {
    let number = |from: &CFDictionary<CFString, CFType>, key: &CFString| {
      from.get(key)?.downcast::<CFNumber>().ok()?.as_i32()
    };
    let Some(selectors) = (unsafe { feature.get(kCTFontFeatureTypeSelectorsKey) })
      .and_then(|list| list.downcast::<CFArray>().ok())
    else {
      continue;
    };
    let selectors = unsafe { selectors.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    for selector in selectors.iter() {
      let pair = [number(&feature, keys[0]), number(&selector, keys[1])];
      tags.extend(match pair.map(|value| value.unwrap_or(-1)) {
        [3, 3] | [37, 1] => Some(*b"smcp"),
        [38, 1] => Some(*b"c2sc"),
        [37, 2] => Some(*b"pcap"),
        [38, 2] => Some(*b"c2pc"),
        _ => None,
      });
    }
  }
  tags
}

fn os2(font: &CTFont, len: usize) -> Option<CFRetained<objc2_core_foundation::CFData>> {
  let tag = u32::from_be_bytes(*b"OS/2");
  // SAFETY: the table is copied out of the font. CoreText ignores the option to exclude synthetic tables.
  let table = unsafe { font.table(tag, CTFontTableOptions::NoOptions)? };
  (table.len() >= len).then_some(table)
}

/// `usWeightClass`. CoreText puts fonts loaded from data on another weight scale (0.2 for Medium), so their
/// matching reads the class.
pub(super) fn weight_class(font: &CTFont) -> Option<f32> {
  let table = os2(font, 6)?;
  let bytes = table.to_vec();
  Some(f32::from(u16::from_be_bytes([bytes[4], bytes[5]])))
    .filter(|class| (1. ..=1000.).contains(class))
}

pub(super) fn typo_metrics(font: &CTFont) -> Option<[f32; 2]> {
  let bytes = os2(font, 72)?.to_vec();
  Some([68, 70].map(|at| f32::from(i16::from_be_bytes([bytes[at], bytes[at + 1]]))))
    .filter(|[ascent, descent]| *ascent > 0. && *descent < 0.)
}
