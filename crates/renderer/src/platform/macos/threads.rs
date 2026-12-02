use super::Sendable;
use crate::platform::threads::{self, Task};
use core_foundation_sys::{
  base::{CFRelease, kCFAllocatorDefault},
  date::CFAbsoluteTimeGetCurrent,
  runloop::{
    CFRunLoopAddSource, CFRunLoopAddTimer, CFRunLoopGetMain, CFRunLoopSourceContext,
    CFRunLoopSourceCreate, CFRunLoopSourceSignal, CFRunLoopTimerContext, CFRunLoopTimerCreate,
    CFRunLoopTimerRef, CFRunLoopTimerSetTolerance, CFRunLoopWakeUp, kCFRunLoopCommonModes,
  },
};
use dispatch2::DispatchQueue;
use objc2::rc::autoreleasepool;
use std::{ffi::c_void, sync::OnceLock, time::Duration};

// A source in the common modes: AppKit does not drain the main dispatch queue in menus and modal panels.
pub(crate) fn main_source() -> usize {
  static SOURCE: OnceLock<usize> = OnceLock::new();
  extern "C" fn drain(_: *const c_void) {
    threads::clear_wake();
    loop {
      let Some(task) = threads::take_main() else {
        return;
      };
      autoreleasepool(|_| task());
    }
  }
  *SOURCE.get_or_init(|| {
    let mut context = CFRunLoopSourceContext {
      version: 0,
      info: std::ptr::null_mut(),
      retain: None,
      release: None,
      copyDescription: None,
      equal: None,
      hash: None,
      schedule: None,
      cancel: None,
      perform: drain,
    };
    // SAFETY: the source lives as long as the process, and run loop calls are thread safe.
    unsafe {
      let source = CFRunLoopSourceCreate(kCFAllocatorDefault, 0, &mut context);
      CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
      source as usize
    }
  })
}

pub(crate) fn native_post(task: Task) {
  threads::enqueue_main(task);
  if threads::signal_main() {
    // SAFETY: the source lives as long as the process, and signaling is thread safe.
    unsafe {
      CFRunLoopSourceSignal(main_source() as _);
      CFRunLoopWakeUp(CFRunLoopGetMain());
    }
  }
}

pub(crate) fn native_after(delay: Duration, job: impl FnOnce() + 'static) {
  extern "C" fn fire(_: CFRunLoopTimerRef, info: *mut c_void) {
    // SAFETY: `info` is the box below, and a one-shot timer fires once.
    let job = unsafe { Box::from_raw(info.cast::<Box<dyn FnOnce()>>()) };
    job();
  }
  let job: Box<Box<dyn FnOnce()>> = Box::new(Box::new(job));
  let mut context = CFRunLoopTimerContext {
    version: 0,
    info: Box::into_raw(job).cast(),
    retain: None,
    release: None,
    copyDescription: None,
  };
  let seconds = delay.as_secs_f64();
  // SAFETY: a one-shot timer that the main run loop keeps until it fires.
  unsafe {
    let timer = CFRunLoopTimerCreate(
      kCFAllocatorDefault,
      CFAbsoluteTimeGetCurrent() + seconds,
      0.,
      0,
      0,
      fire,
      &mut context,
    );
    // Common modes run it in nested loops too, and a small tolerance keeps coalescing from delaying it.
    CFRunLoopTimerSetTolerance(timer, (seconds / 10.).min(0.001));
    CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
    CFRelease(timer.cast());
  }
}

// Runs on the main dispatch queue, which AppKit serves only outside nested loops.
pub(crate) fn post_local(job: impl FnOnce() + 'static) {
  let job = Sendable::new(job);
  DispatchQueue::main().exec_async(move || job.take()());
}
