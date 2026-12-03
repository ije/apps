/// One cell of a row. Colors are `0x01RRGGBB`, or 0 for the default color.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Cell {
  pub ch: u32,
  pub fg: u32,
  pub bg: u32,
  pub underline: u32,
  /// Bits 0 to 7: bold, italic, faint, blink, inverse, invisible, strikethrough, overline. Bits 8 to 10:
  /// the underline style. Bit 11: wide. Bit 12: the spacer of a wide cell. Bit 13: selected.
  pub flags: u16,
  /// The count of codepoints after `ch`. They are in `Frame::extras`, in cell order.
  pub extra: u16,
}

/// A rectangle of an image on the screen.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
  /// The generation of the image. It is the key of the pixels for `apps_terminal_image`, and no other
  /// image ever has it.
  pub image: u64,
  pub id: u32,
  /// 0: below the backgrounds of the cells, 1: below the text, 2: above the text.
  pub layer: u32,
  pub z: i32,
  /// The top left cell, which can be outside the grid.
  pub col: i32,
  pub row: i32,
  /// In pixels: the offset in that cell, the size, and the part of the image to show.
  pub x: u32,
  pub y: u32,
  pub width: u32,
  pub height: u32,
  pub source: [u32; 4],
}

/// The rows that changed since the last frame. The pointers are valid until the next frame.
#[repr(C)]
pub struct Frame {
  pub cols: u16,
  pub rows: u16,
  pub cursor_x: u16,
  pub cursor_y: u16,
  /// 0: no cursor. Else 1 bar, 2 block, 3 underline, 4 hollow block.
  pub cursor: u8,
  pub cursor_blinks: u8,
  pub cursor_wide: u8,
  /// All rows are in the frame.
  pub full: u8,
  pub foreground: u32,
  pub background: u32,
  pub cursor_color: u32,
  /// The count of rows. Row `i` is `ys[i]` and has the cells from `i * cols`.
  pub count: u32,
  pub ys: *const u16,
  pub cells: *const Cell,
  pub extras: *const u32,
  /// All images of the screen, in the order to draw them.
  pub placements: *const Placement,
  pub placed: u32,
  /// The time in ms until an animated image has its next picture, or 0. In a frame without data, the
  /// time until the program stops holding the screen.
  pub wait: u32,
  /// In rows: all rows with the scrollback, the first row of the screen, and the rows of the screen.
  pub scroll: [u32; 3],
}
