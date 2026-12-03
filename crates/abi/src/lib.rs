#![no_std]

pub mod terminal;
pub mod webgpu;

pub type Alloc = extern "C" fn(output: *mut core::ffi::c_void, length: usize) -> *mut u8;
