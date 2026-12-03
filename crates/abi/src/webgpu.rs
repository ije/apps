use core::ffi::c_void;

pub const ABI: u32 = 1;

// Only `wake` and `drop_waker` may be called from other threads.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
  pub read: extern "C" fn(index: usize, length: *mut usize) -> *const u8,
  pub write: extern "C" fn(bytes: *const u8, length: usize) -> usize,
  pub waker: extern "C" fn() -> *mut c_void,
  pub wake: extern "C" fn(waker: *mut c_void),
  pub drop_waker: extern "C" fn(waker: *mut c_void),
}
