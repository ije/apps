use super::{lock, native_post};
#[cfg(not(target_os = "linux"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
  cell::{Cell, RefCell},
  collections::{BTreeMap, VecDeque},
  sync::{Arc, Condvar, Mutex},
  time::{Duration, Instant},
};

pub(crate) type Task = Box<dyn FnOnce() + Send>;

struct Inbox {
  tasks: VecDeque<Task>,
  // Set when the thread ended. Later tasks are dropped.
  generation: u64,
  closed: bool,
  late: usize,
}

pub(crate) struct Queue {
  inbox: Mutex<Inbox>,
  ready: Condvar,
}

impl Queue {
  const fn new() -> Self {
    let inbox = Inbox {
      tasks: VecDeque::new(),
      closed: false,
      generation: 0,
      late: 0,
    };
    Self {
      inbox: Mutex::new(inbox),
      ready: Condvar::new(),
    }
  }
}

// A native callback can outlive its window. The generation prevents it from reaching a later owner.
#[derive(Clone, Copy)]
pub(crate) struct AppThread {
  queue: &'static Queue,
  generation: u64,
}

impl AppThread {
  fn same(self, other: Self) -> bool {
    std::ptr::eq(self.queue, other.queue) && self.generation == other.generation
  }

  pub(crate) fn is_current(self) -> bool {
    LOCAL.with(|local| local.queue.get().is_some_and(|here| here.same(self)))
  }

  pub(super) fn late(self) -> bool {
    let inbox = lock(&self.queue.inbox);
    inbox.closed || inbox.generation != self.generation || inbox.late != 0
  }
}

static SPARE: Mutex<Vec<&'static Queue>> = Mutex::new(Vec::new());

// While main waits in `ask`, it runs these tasks, so a page that waits for main cannot deadlock it.
static MAIN: Queue = Queue::new();
#[cfg(not(target_os = "linux"))]
static MAIN_SIGNALED: AtomicBool = AtomicBool::new(false);
static LIVE: Mutex<Vec<AppThread>> = Mutex::new(Vec::new());
static LEFT: Condvar = Condvar::new();

const ASK_LIMIT: Duration = Duration::from_millis(100);

type Timers = BTreeMap<(Instant, u64), Box<dyn FnOnce()>>;

struct Local {
  queue: Cell<Option<AppThread>>,
  ending: Cell<bool>,
  timers: RefCell<Timers>,
  arrivals: Cell<u64>,
}

thread_local! {
    static LOCAL: Local = const {
        Local {
            queue: Cell::new(None),
            ending: Cell::new(false),
            timers: RefCell::new(BTreeMap::new()),
            arrivals: Cell::new(0),
        }
    };
}

pub(crate) fn post(thread: AppThread, task: Task) {
  let mut inbox = lock(&thread.queue.inbox);
  if inbox.closed || inbox.generation != thread.generation {
    return;
  }
  inbox.tasks.push_back(task);
  drop(inbox);
  thread.queue.ready.notify_all();
}

pub(super) fn enqueue_main(task: Task) {
  post(
    AppThread {
      queue: &MAIN,
      generation: 0,
    },
    task,
  );
}

#[cfg(not(target_os = "linux"))]
pub(super) fn signal_main() -> bool {
  !MAIN_SIGNALED.swap(true, Ordering::AcqRel)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn clear_wake() {
  MAIN_SIGNALED.store(false, Ordering::Release);
}

#[cfg(not(target_os = "linux"))]
pub(super) fn take_main() -> Option<Task> {
  lock(&MAIN.inbox).tasks.pop_front()
}

#[cfg(target_os = "windows")]
pub(super) fn main_count() -> usize {
  lock(&MAIN.inbox).tasks.len()
}

#[inline]
fn perform(job: impl FnOnce()) {
  #[cfg(target_os = "macos")]
  objc2::rc::autoreleasepool(|_| job());
  #[cfg(not(target_os = "macos"))]
  job();
}

pub(crate) fn native_sync<R: Send>(job: impl FnOnce() -> R + Send) -> R {
  if super::on_main() {
    return job();
  }
  // Wakes the caller even when main drops the task without running it.
  struct Done<'a>(&'a (Mutex<bool>, Condvar));
  impl Drop for Done<'_> {
    fn drop(&mut self) {
      // Notify under the lock: the caller frees the pair as soon as it sees the flag.
      let mut finished = lock(&self.0.0);
      *finished = true;
      self.0.1.notify_all();
    }
  }
  let signal = (Mutex::new(false), Condvar::new());
  let mut out = None;
  let task: Box<dyn FnOnce() + Send + '_> = {
    let (done, out) = (Done(&signal), &mut out);
    Box::new(move || {
      *out = Some(job());
      drop(done);
    })
  };
  // SAFETY: this thread waits below until the task ran or was dropped, so its borrows outlive it.
  native_post(unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Task>(task) });
  let mut finished = lock(&signal.0);
  while !*finished {
    finished = signal.1.wait(finished).unwrap_or_else(|e| e.into_inner());
  }
  drop(finished);
  out.expect("The main thread dropped its work")
}

enum Answer<R> {
  Pending,
  Ready(R),
  Dropped,
}

pub(crate) fn ask<R: Send + 'static>(
  thread: AppThread,
  job: impl FnOnce() -> R + Send + 'static,
) -> Option<R> {
  ask_within(thread, ASK_LIMIT, job)
}

// Waits only while the thread owes no earlier answer, so a hung page cannot block main again and again.
pub(crate) fn ask_within<R: Send + 'static>(
  thread: AppThread,
  limit: Duration,
  job: impl FnOnce() -> R + Send + 'static,
) -> Option<R> {
  if thread.is_current() {
    return Some(job());
  }
  if !super::on_main() {
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    post(
      thread,
      Box::new(move || {
        let _ = reply.send(job());
      }),
    );
    return answer.recv_timeout(limit).ok();
  }
  {
    let inbox = lock(&thread.queue.inbox);
    if inbox.closed || thread.generation != inbox.generation {
      return None;
    }
  }
  let answer = Arc::new(Mutex::new(Answer::Pending));
  let slot = answer.clone();
  post(
    thread,
    Box::new(move || {
      let value = job();
      {
        let mut slot = lock(&slot);
        match *slot {
          Answer::Dropped => {
            lock(&thread.queue.inbox).late -= 1;
          }
          _ => *slot = Answer::Ready(value),
        }
      }
      // Take the lock the waiter holds between its check and its wait, so the wake cannot fall between.
      drop(lock(&MAIN.inbox));
      MAIN.ready.notify_all();
    }),
  );
  let patient = !thread.late();
  let deadline = Instant::now() + limit;
  let mut inbox = lock(&MAIN.inbox);
  loop {
    {
      let mut slot = lock(&answer);
      if let Answer::Ready(_) = *slot {
        let Answer::Ready(value) = std::mem::replace(&mut *slot, Answer::Pending) else {
          unreachable!()
        };
        return Some(value);
      }
      if !patient || Instant::now() >= deadline {
        *slot = Answer::Dropped;
        let mut inbox = lock(&thread.queue.inbox);
        if thread.generation == inbox.generation && !inbox.closed {
          inbox.late += 1;
        }
        return None;
      }
    }
    match inbox.tasks.pop_front() {
      Some(task) => {
        drop(inbox);
        perform(task);
        inbox = lock(&MAIN.inbox);
      }
      None => {
        let left = deadline.saturating_duration_since(Instant::now());
        inbox = MAIN
          .ready
          .wait_timeout(inbox, left)
          .unwrap_or_else(|e| e.into_inner())
          .0;
      }
    }
  }
}

pub(crate) fn app_thread() -> AppThread {
  LOCAL
    .with(|local| local.queue.get())
    .expect("Not a render thread")
}

pub(crate) fn waiting() -> bool {
  LOCAL.with(|local| {
    let queue = match local.queue.get() {
      Some(thread) => thread.queue,
      None if super::on_main() => &MAIN,
      None => return false,
    };
    local
      .timers
      .borrow()
      .first_key_value()
      .is_some_and(|(key, _)| key.0 <= Instant::now())
      || !lock(&queue.inbox).tasks.is_empty()
  })
}

pub(crate) fn end_thread() {
  LOCAL.with(|local| local.ending.set(true));
}

pub(crate) type TimerKey = (Instant, u64);

pub(crate) fn run_after(delay: Duration, job: impl FnOnce() + 'static) -> TimerKey {
  LOCAL.with(|local| {
    let order = local.arrivals.get();
    local.arrivals.set(order.wrapping_add(1));
    let key = (Instant::now() + delay, order);
    local.timers.borrow_mut().insert(key, Box::new(job));
    key
  })
}

// Removes a timer of this thread, so it doesn't wake the thread.
pub(crate) fn cancel(key: TimerKey) {
  let _ = LOCAL.try_with(|local| {
    let job = local.timers.borrow_mut().remove(&key);
    drop(job);
  });
}

fn leave(thread: AppThread) {
  lock(&LIVE).retain(|live| !live.same(thread));
  LEFT.notify_all();
}

#[cfg(target_os = "linux")]
pub(super) fn run_main_queue() {
  run_queue(&MAIN);
}

fn run_queue(queue: &Queue) {
  while !LOCAL.with(|local| local.ending.get()) {
    let next = LOCAL.with(|local| {
      local
        .timers
        .borrow()
        .first_key_value()
        .map(|(due, _)| due.0)
    });
    let mut inbox = lock(&queue.inbox);
    let task = loop {
      if let Some(task) = inbox.tasks.pop_front() {
        break Some(task);
      }
      let Some(next) = next else {
        inbox = queue.ready.wait(inbox).unwrap_or_else(|e| e.into_inner());
        continue;
      };
      let Some(left) = next
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
      else {
        break None;
      };
      inbox = queue
        .ready
        .wait_timeout(inbox, left)
        .unwrap_or_else(|e| e.into_inner())
        .0;
    };
    drop(inbox);
    perform(|| {
      if let Some(task) = task {
        task();
      }
      let now = Instant::now();
      while let Some(job) = LOCAL.with(|local| {
        let mut timers = local.timers.borrow_mut();
        let entry = timers.first_entry().filter(|entry| entry.key().0 <= now)?;
        Some(entry.remove())
      }) {
        job();
      }
      // No run loop commits Core Animation changes on this thread.
      #[cfg(target_os = "macos")]
      objc2_quartz_core::CATransaction::flush();
    });
  }
}

pub(crate) fn spawn_render(
  init: impl FnOnce() + Send + 'static,
  teardown: impl FnOnce() + Send + 'static,
) {
  let storage = lock(&SPARE)
    .pop()
    .unwrap_or_else(|| Box::leak(Box::new(Queue::new())));
  let queue = {
    let mut inbox = lock(&storage.inbox);
    inbox.generation = inbox
      .generation
      .checked_add(1)
      .expect("render thread generation overflow");
    inbox.closed = false;
    inbox.late = 0;
    AppThread {
      queue: storage,
      generation: inbox.generation,
    }
  };
  post(queue, Box::new(init));
  lock(&LIVE).push(queue);
  // Page boxes recurse as deep as the stack allows, so this matches the main thread's stack.
  let thread = std::thread::Builder::new()
    .name("apps-render".into())
    .stack_size(64 << 20);
  let spawned = thread.spawn(move || {
    // SAFETY: changes only the class of this thread, which draws for the user like main.
    #[cfg(target_os = "macos")]
    unsafe {
      libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
    LOCAL.with(|local| local.queue.set(Some(queue)));
    run_queue(storage);
    let rest = {
      let mut inbox = lock(&storage.inbox);
      inbox.closed = true;
      std::mem::take(&mut inbox.tasks)
    };
    drop(rest);
    // Timers can own page state that needs other thread locals, so they go first.
    perform(|| {
      LOCAL.with(|local| local.timers.take());
      teardown();
      #[cfg(target_os = "macos")]
      objc2_quartz_core::CATransaction::flush();
    });
    // The thread counts as stopped only now, or the process could exit during teardown.
    leave(queue);
    lock(&SPARE).push(storage);
  });
  spawned.expect("Cannot start a render thread");
}

pub(crate) fn park_render() {
  let live = lock(&LIVE).clone();
  for queue in live {
    post(
      queue,
      Box::new(move || {
        leave(queue);
        loop {
          std::thread::park();
        }
      }),
    );
  }
  let live = lock(&LIVE);
  let _ = LEFT.wait_timeout_while(live, 3 * ASK_LIMIT, |live| !live.is_empty());
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::mpsc;

  #[test]
  fn a_dropped_timer_leaves_nothing_to_wake_the_thread() {
    let kept = super::super::timer(Duration::ZERO, || {});
    drop(super::super::timer(Duration::ZERO, || panic!("cancelled")));
    assert_eq!(LOCAL.with(|local| local.timers.borrow().len()), 1);
    kept.detach();
    assert_eq!(LOCAL.with(|local| local.timers.borrow().len()), 1);
  }

  #[test]
  fn a_closed_page_discards_its_timers_and_late_callbacks() {
    let (started, receive) = mpsc::channel();
    let (finished, stopped) = mpsc::channel();
    let (timer, cancelled) = mpsc::channel();
    spawn_render(
      move || {
        started.send(app_thread()).unwrap();
        run_after(Duration::from_secs(60), move || timer.send(()).unwrap());
        end_thread();
      },
      move || finished.send(()).unwrap(),
    );
    let old = receive.recv_timeout(Duration::from_secs(3)).unwrap();
    stopped.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(cancelled.recv().is_err());
    let (callback, stale) = mpsc::channel();
    post(old, Box::new(move || callback.send(()).unwrap()));
    assert!(stale.recv().is_err());
    assert_eq!(ask(old, || 1), None);
  }
}
