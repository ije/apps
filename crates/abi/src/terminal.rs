use super::Alloc;
use core::ffi::c_void;

mod records;
pub use records::{Cell, Frame, Placement};

pub const ABI: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
  pub waker: extern "C" fn() -> *mut c_void,
  pub wake: extern "C" fn(waker: *mut c_void),
  pub drop_waker: extern "C" fn(waker: *mut c_void),
  /// Decodes a PNG image for the terminal. It writes the width and the height to `size` and RGBA pixels
  /// to the memory from `alloc`, which can be null.
  pub decode_png: extern "C" fn(
    data: *const u8,
    length: usize,
    size: *mut u32,
    output: *mut c_void,
    alloc: Alloc,
  ) -> bool,
}
