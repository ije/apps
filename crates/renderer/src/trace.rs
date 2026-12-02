// Layout work per frame of the thread, which debug builds print as one line with `APPS_TRACE_LAYOUT=1`.
use std::cell::Cell;

#[derive(Clone, Copy, Debug)]
#[repr(u8)]
pub enum Count {
  Passes,
  Settles,
  Builds,
  Layouts,
  Perform,
  Size,
  Hidden,
  Cached,
  Text,
  Elements,
  Kept,
  Creates,
  Reads,
  Replays,
  Grids,
  Intrinsic,
  Misses,
  Measures,
  Prepaints,
  Keeps,
  Skips,
  Shifts,
  Paints,
  Culls,
  Copies,
  Restarts,
  Spacers,
  Wakes,
}

const COUNTS: usize = Count::Wakes as usize + 1;

thread_local! {
  static TOTALS: [Cell<u32>; COUNTS] = const { [const { Cell::new(0) }; COUNTS] };
  static MUTED: Cell<bool> = const { Cell::new(false) };
}

static ON: std::sync::LazyLock<bool> =
  std::sync::LazyLock::new(|| std::env::var_os("APPS_TRACE_LAYOUT").is_some());

pub fn on() -> bool {
  *ON
}

pub fn add(count: Count) {
  if !MUTED.get() {
    TOTALS.with(|totals| totals[count as usize].set(totals[count as usize].get() + 1));
  }
}

#[cfg(test)]
pub(crate) fn take(count: Count) -> u32 {
  TOTALS.with(|totals| totals[count as usize].replace(0))
}

// The debug checks build again what a frame keeps, and that work is not counted.
pub fn muted<T>(run: impl FnOnce() -> T) -> T {
  let was = MUTED.replace(true);
  let value = run();
  MUTED.set(was);
  value
}

pub(crate) fn print() {
  TOTALS.with(|totals| {
    if !*ON {
      return totals.iter().for_each(|total| total.set(0));
    }
    let mut line = String::from("LAYOUT");
    for (index, total) in totals.iter().enumerate() {
      // SAFETY: `Count` is a `u8` enum with `COUNTS` variants from 0.
      let count: Count = unsafe { std::mem::transmute(index as u8) };
      line += &format!(" {count:?}={}", total.replace(0));
    }
    eprintln!("{line}");
  });
}
