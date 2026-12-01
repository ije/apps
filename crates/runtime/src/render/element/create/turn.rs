use super::super::kept::{Query, hashed};
use super::super::margin::definite_height;
use super::cx::{Cx, Turn};
use crate::css::properties::Prop;
use crate::render::layout::size::turned;
use renderer::{Corners, Length, Radii, point};

/// The turned layout of a box whose writing mode is orthogonal to the one of its parent.
pub(super) fn turn(
  cx: &Cx<'_>,
  margin: [f32; 4],
  padding: [f32; 4],
  borders: [f32; 4],
) -> Option<Turn> {
  cx.style.get(Prop::WRITING_MODE)?;
  let build = cx.reader;
  cx.reader.parent(cx.id, Prop::WRITING_MODE);
  let clockwise = turned(build.doc, build.styles, cx.id).filter(|_| cx.id != 0)?;
  let (style, units, containing) = (cx.style, cx.units, cx.containing);
  let sides = match style.get(Prop::BOX_SIZING) {
    Some("border-box") => [0.; 2],
    _ => [[3, 1], [0, 2]]
      .map(|[start, end]| padding[start] + padding[end] + borders[start] + borders[end]),
  };
  let definite = definite_height(build.doc, build.styles, cx.parent);
  build.log(Query::Definite(cx.id as u32), 0, hashed(definite));
  let definite = definite == Some(true);
  let length = |prop, axis: usize| {
    style
      .get(prop)
      .filter(|value| axis == 0 || definite || !value.contains('%'))
      .and_then(|value| units.resolve(value, containing[axis]))
      .map(|value| value.max(0.) + sides[axis])
  };
  let outer = [margin[1] + margin[3], margin[0] + margin[2]];
  // The room of the lines is the size of the containing block across its own lines where that is definite, or else
  // the size of the viewport along the lines.
  let vertical = style
    .get(Prop::WRITING_MODE)
    .is_some_and(|value| !value.starts_with("horizontal"));
  let fixed = match vertical {
    true => definite,
    false => (cx.parent).is_some_and(|parent| {
      (build.styles.values[parent].get(Prop::WIDTH))
        .is_some_and(|value| value != "auto" && !value.contains('%'))
    }),
  };
  let room = match fixed {
    true => containing[1] - outer[1],
    false => units.viewport[usize::from(vertical)],
  };
  let sizes = |[size, min, max]: [Prop; 3], axis| [size, min, max].map(|prop| length(prop, axis));
  Some(Turn {
    clockwise,
    inline: sizes([Prop::HEIGHT, Prop::MIN_HEIGHT, Prop::MAX_HEIGHT], 1),
    block: sizes([Prop::WIDTH, Prop::MIN_WIDTH, Prop::MAX_WIDTH], 0),
    room,
  })
}

/// Gives the box of a turned layout the sizes of its style along and across its lines, and the corners and shadows
/// of its frame.
pub(super) fn turn_style(style: &mut renderer::Style, turn: &Turn) {
  let length = |size: Option<f32>| size.map_or(Length::Auto, |size| renderer::px(size).into());
  [style.size.width, style.min_size.width, style.max_size.width] = turn.inline.map(length);
  [
    style.size.height,
    style.min_size.height,
    style.max_size.height,
  ] = turn.block.map(length);
  style.aspect_ratio = None;
  style.content_box = false;
  style.corner_radii = turn_corners(std::mem::take(&mut style.corner_radii), turn.clockwise);
  for shadow in &mut style.box_shadow {
    let [x, y] = [shadow.offset.x, shadow.offset.y];
    shadow.offset = match turn.clockwise {
      true => point(y, -x),
      false => point(-y, x),
    };
  }
}

fn corners<T>(
  Corners {
    top_left,
    top_right,
    bottom_right,
    bottom_left,
  }: Corners<T>,
  clockwise: bool,
) -> Corners<T> {
  match clockwise {
    true => Corners {
      top_left: top_right,
      top_right: bottom_right,
      bottom_right: bottom_left,
      bottom_left: top_left,
    },
    false => Corners {
      top_left: bottom_left,
      top_right: top_left,
      bottom_right: top_right,
      bottom_left: bottom_right,
    },
  }
}

pub(super) fn turn_corners(radii: Radii<Length>, clockwise: bool) -> Radii<Length> {
  Radii {
    x: corners(radii.y, clockwise),
    y: corners(radii.x, clockwise),
    shape: corners(radii.shape, clockwise),
  }
}
