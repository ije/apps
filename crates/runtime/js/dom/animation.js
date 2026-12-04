class AnimationPlaybackEvent extends Event {
  constructor(type, init = {}) {
    super(type, init);
    this.currentTime = init?.currentTime ?? null;
    this.timelineTime = init?.timelineTime ?? null;
  }
}
const liveAnimations = new Set();
let scrollWatch = false;
const percentOf = value =>
  value?.unit === 'percent'
    ? value.value
    : typeof value === 'string' && value.endsWith('%')
      ? parseFloat(value)
      : value;
let animationIds = 0;
const pendingAnimations = new Set();
let readyAnimation;
// As in Chrome, an element with no box can't take committed styles: a disconnected one, one in a `display: none` or `content-visibility: hidden` box of the flat tree, or one with `display: contents`.
const boxless = target => {
  if (!target.isConnected) return true;
  for (let node = target; node; node = node.assignedSlot ?? node.parentElement ?? node.parentNode?.host) {
    const style = getComputedStyle(node);
    if (
      style.display === 'none' ||
      (node === target && style.display === 'contents') ||
      (node !== target && style.contentVisibility === 'hidden')
    )
      return true;
  }
  return false;
};
class Animation extends EventTarget {
  #id = ++animationIds;
  #effect = null;
  #timeline;
  #start = null;
  #hold = null;
  #rate = 1;
  #pendingRate = null;
  #task = null;
  #previous = null;
  #finished;
  #settle;
  #fail;
  #done = false;
  #queued = false;
  #ready;
  #readyResolve = null;
  #readyReject = null;
  #timer;
  #replace = 'active';
  #synced = null;
  #sent = null;
  #range = ['normal', 'normal'];
  static {
    retimed = animation => animation.#update(false, false);
    animationOrder = animation => animation.#id;
    filling = animation => animation.#fills();
    replaceable = animation =>
      animation.#replace === 'active' && animation.playState === 'finished' && animation.#fills();
    readyAnimation = animation => animation.#commit();
  }
  constructor(effect = null, timeline = documentTimeline) {
    super();
    this.id = '';
    this.#timeline = timeline;
    this.#ready = Promise.resolve(this);
    this.#reset();
    this.effect = effect;
  }
  #reset() {
    this.#done = false;
    this.#finished = new Promise((resolve, reject) => {
      this.#settle = resolve;
      this.#fail = reject;
    });
    this.#finished.catch(() => {});
  }
  #wait() {
    this.#ready = new Promise((resolve, reject) => {
      this.#readyResolve = resolve;
      this.#readyReject = reject;
    });
    this.#ready.catch(() => {});
  }
  #resolve() {
    this.#readyResolve?.(this);
    this.#readyResolve = this.#readyReject = null;
  }
  #schedule() {
    pendingAnimations.add(this);
    requestFrame();
  }
  #now() {
    const time = this.#timeline?.currentTime ?? null;
    return time?.value ?? time;
  }
  #scroll() {
    return this.#timeline instanceof ScrollTimeline ? this.#timeline : null;
  }
  #current() {
    if (this.#hold !== null) return this.#hold;
    const now = this.#now();
    return this.#start === null || now === null ? null : (now - this.#start) * this.#rate;
  }
  #effective() {
    return this.#pendingRate ?? this.#rate;
  }
  #apply() {
    if (this.#pendingRate !== null) {
      this.#rate = this.#pendingRate;
      this.#pendingRate = null;
    }
  }
  // A scroll-driven animation counts in percent of its timeline, and ends with its range.
  #end() {
    const scroll = this.#scroll(),
      state = scroll && scrollState(scroll, ...this.#range);
    return scroll
      ? state?.[4] == null
        ? 100
        : state[4] - state[3]
      : this.#effect
        ? computedTiming(effects.get(this.#effect).timing, null, 1).endTime
        : 0;
  }
  #fills() {
    const fill = this.#effect ? effects.get(this.#effect).timing.fill : 'none';
    return this.#rate < 0 ? fill === 'backwards' || fill === 'both' : fill === 'forwards' || fill === 'both';
  }
  #seek(time) {
    const now = this.#now();
    if (this.#hold !== null || this.#start === null || now === null || this.#rate === 0) this.#hold = time;
    else this.#start = now - time / this.#rate;
    if (now === null) this.#start = null;
    this.#previous = null;
  }
  get effect() {
    return this.#effect;
  }
  set effect(effect) {
    if (effect === this.#effect) return;
    if (effect !== null && !(effect instanceof KeyframeEffect))
      throw new TypeError('The effect must be a KeyframeEffect');
    if (this.#effect) effects.get(this.#effect).animation = null;
    if (effect) {
      const owner = effects.get(effect).animation;
      if (owner) owner.effect = null;
      effects.get(effect).animation = this;
    }
    this.#effect = effect;
    this.#update(false, false);
  }
  get timeline() {
    return this.#timeline;
  }
  set timeline(timeline) {
    const time = this.#current(),
      running = this.#start !== null && this.#hold === null;
    this.#timeline = timeline ?? null;
    if (time !== null) {
      this.#start = null;
      this.#hold = time;
      if (running) {
        this.#task ??= 'play';
        this.#schedule();
      }
    }
    this.#update(false, false);
  }
  get startTime() {
    return this.#scroll() && this.#start !== null ? unitValue(this.#start, 'percent') : this.#start;
  }
  _length() {
    return this.#scroll() ? this.#end() : null;
  }
  get rangeStart() {
    return rangeOf(this.#range[0]);
  }
  set rangeStart(value) {
    this.#range[0] = rangeText(value);
    this.#update(false, false);
  }
  get rangeEnd() {
    return rangeOf(this.#range[1]);
  }
  set rangeEnd(value) {
    this.#range[1] = rangeText(value);
    this.#update(false, false);
  }
  set startTime(value) {
    const time = value == null ? null : finite(percentOf(value));
    if (this.#now() === null && time !== null) this.#hold = null;
    const previous = this.#current();
    this.#apply();
    this.#start = time;
    if (time === null) this.#hold = previous;
    else if (this.#rate !== 0) this.#hold = null;
    if (this.pending) {
      this.#task = null;
      this.#resolve();
    }
    this.#update(true, false);
  }
  get currentTime() {
    const time = this.#current();
    return this.#scroll() && time !== null ? unitValue(time, 'percent') : time;
  }
  set currentTime(value) {
    if (value == null) {
      if (this.#current() !== null) throw new TypeError('The current time cannot be null');
      return;
    }
    const time = finite(percentOf(value));
    this.#seek(time);
    if (this.#task === 'pause') {
      this.#hold = time;
      this.#apply();
      this.#start = null;
      this.#task = null;
      this.#resolve();
    }
    this.#update(true, false);
  }
  get playbackRate() {
    return this.#rate;
  }
  set playbackRate(value) {
    value = finite(value);
    this.#pendingRate = null;
    const time = this.#current();
    this.#rate = value;
    if (time !== null) this.currentTime = time;
    else this.#update(false, false);
  }
  updatePlaybackRate(value) {
    const state = this.playState;
    this.#pendingRate = finite(value);
    if (this.pending) return;
    if (state === 'running') return this.#play(false);
    if (state === 'finished') {
      const now = this.#now(),
        unconstrained = this.#start !== null && now !== null ? (now - this.#start) * this.#rate : null;
      this.#start =
        this.#pendingRate === 0
          ? now
          : unconstrained === null || now === null
            ? null
            : now - unconstrained / this.#pendingRate;
    }
    this.#apply();
    this.#update(false, false);
  }
  get playState() {
    const time = this.#current();
    if (time === null && this.#start === null && !this.pending) return 'idle';
    if (this.#task === 'pause' || (this.#start === null && this.#task !== 'play')) return 'paused';
    const rate = this.#effective();
    return time !== null && ((rate > 0 && time >= this.#end()) || (rate < 0 && time <= 0))
      ? 'finished'
      : 'running';
  }
  get replaceState() {
    return this.#replace;
  }
  get pending() {
    return this.#task !== null;
  }
  get ready() {
    return this.#ready;
  }
  get finished() {
    return this.#finished;
  }
  // Browsers resolve the promises at once but fire the events in a later task.
  #fire(type, timelineTime, currentTime = this.#current()) {
    setTimeout(() => this.dispatchEvent(new AnimationPlaybackEvent(type, { currentTime, timelineTime })));
  }
  #commit() {
    const now = this.#now();
    if (now === null || !this.pending) return;
    const task = this.#task;
    this.#task = null;
    if (task === 'play') {
      if (this.#hold !== null) {
        this.#apply();
        this.#start = this.#rate === 0 ? now : now - this.#hold / this.#rate;
        if (this.#rate !== 0) this.#hold = null;
      } else if (this.#start !== null && this.#pendingRate !== null) {
        const time = (now - this.#start) * this.#rate;
        this.#apply();
        if (this.#rate === 0) this.#hold = time;
        else this.#start = now - time / this.#rate;
      }
    } else {
      if (this.#start !== null && this.#hold === null) this.#hold = (now - this.#start) * this.#rate;
      this.#apply();
      this.#start = null;
    }
    this.#resolve();
    this.#update(false, false);
  }
  play() {
    this.#play(true);
  }
  #play(rewind) {
    const aborted = this.#task === 'pause',
      time = this.#current(),
      end = this.#end(),
      rate = this.#effective();
    let seek = null;
    if (rewind && rate > 0 && (time === null || time < 0 || time >= end)) seek = 0;
    else if (rewind && rate < 0 && (time === null || time <= 0 || time > end)) {
      if (end === Infinity)
        throw new DOMException('Cannot play an endless animation in reverse', 'InvalidStateError');
      seek = end;
    } else if (rate === 0 && time === null) seek = 0;
    // Like Chrome, a scroll-driven animation that plays from its start starts at the edge of its range.
    if (seek !== null && this.#scroll()) {
      const state = scrollState(this.#scroll(), ...this.#range);
      this.#start = state?.[3] == null ? 0 : rate < 0 ? state[4] : state[3];
      this.#hold = null;
      this.#task = null;
      this.#update(false, false);
      return;
    }
    if (seek !== null) this.#hold = seek;
    if (this.#hold !== null) this.#start = null;
    const waiting = this.pending;
    this.#task = null;
    if (this.#hold === null && seek === null && !aborted && this.#pendingRate === null) return;
    if (!waiting) this.#wait();
    this.#task = 'play';
    this.#schedule();
    this.#update(false, false);
  }
  pause() {
    if (this.#task === 'pause' || this.playState === 'paused') return;
    if (this.#current() === null) {
      const end = this.#end();
      if (this.#effective() < 0 && end === Infinity)
        throw new DOMException('Cannot pause an endless animation in reverse', 'InvalidStateError');
      this.#hold = this.#effective() < 0 ? end : 0;
    }
    if (!this.#task) this.#wait();
    this.#task = 'pause';
    this.#schedule();
    this.#update(false, false);
  }
  finish() {
    const end = this.#end(),
      rate = this.#effective();
    if (rate === 0 || (rate > 0 && end === Infinity))
      throw new DOMException('Cannot finish the animation', 'InvalidStateError');
    this.#apply();
    const limit = this.#rate > 0 ? end : 0,
      now = this.#now();
    this.#seek(limit);
    if (this.#start === null && now !== null) this.#start = now - limit / this.#rate;
    if (this.pending && this.#start !== null) {
      if (this.#task === 'pause') this.#hold = null;
      this.#task = null;
      this.#resolve();
    }
    this.#update(true, true);
  }
  cancel() {
    if (this.playState !== 'idle') {
      if (this.pending) {
        this.#task = null;
        this.#apply();
        this.#readyReject?.(new DOMException('The animation was canceled', 'AbortError'));
        this.#readyResolve = this.#readyReject = null;
        this.#ready = Promise.resolve(this);
      }
      if (!this.#done) this.#fail(new DOMException('The animation was canceled', 'AbortError'));
      this.#reset();
      this.#fire('cancel', this.#now(), null);
    }
    this.#start = this.#hold = null;
    this.#update(false, false);
  }
  reverse() {
    if (this.#now() === null)
      throw new DOMException('The animation has no active timeline', 'InvalidStateError');
    const original = this.#pendingRate;
    this.#pendingRate = -this.#effective();
    try {
      this.#play(true);
    } catch (error) {
      this.#pendingRate = original;
      throw error;
    }
  }
  persist() {
    this.#replace = 'persisted';
  }
  commitStyles() {
    const effect = this.#effect && effects.get(this.#effect),
      target = effect?.target;
    if (!target) return;
    if (effect.pseudo) throw new DOMException('The target is not rendered', 'NoModificationAllowedError');
    if (boxless(target)) throw new DOMException('Target element is not rendered.', 'InvalidStateError');
    const synced = this.#synced !== null;
    if (!synced) this.#sync(true);
    const values = call('dom.animated', target._id, this.#id) ?? {};
    if (!synced) this.#sync();
    for (const frame of effect.frames)
      for (const [name] of frame.props)
        if (values[name] !== undefined) target.style.setProperty(name, values[name]);
  }
  #update(seek, now) {
    const end = this.#end(),
      rate = this.#rate,
      time = this.#now();
    const unconstrained = seek
      ? this.#current()
      : this.#start !== null && time !== null
        ? (time - this.#start) * rate
        : null;
    if (unconstrained !== null && this.#start !== null && !this.pending) {
      if (rate > 0 && unconstrained >= end)
        this.#hold = seek ? unconstrained : Math.max(this.#previous ?? end, end);
      else if (rate < 0 && unconstrained <= 0)
        this.#hold = seek ? unconstrained : Math.min(this.#previous ?? 0, 0);
      else if (rate !== 0 && time !== null) {
        if (seek && this.#hold !== null) this.#start = time - this.#hold / rate;
        this.#hold = null;
      }
    }
    this.#previous = this.#current();
    clearTimeout(this.#timer);
    const state = this.playState;
    if (state === 'finished') {
      if (!this.#done && !this.#queued) {
        this.#queued = true;
        const notify = () => {
          this.#queued = false;
          if (this.playState !== 'finished' || this.#done) return;
          this.#done = true;
          this.#settle(this);
          this.#fire('finish', this.#now());
          if (this.#fills()) this.#replaceOlder();
        };
        if (now) notify();
        else microtask(notify);
      }
    } else {
      if (this.#done) this.#reset();
      if (state === 'running' && !this.pending && rate !== 0) {
        const left = rate > 0 ? (end - this.#previous) / rate : this.#previous / -rate;
        if (Number.isFinite(left) && !this.#scroll())
          this.#timer = setTimeout(() => this.#update(false, false), Math.max(0, left));
      }
    }
    if (
      state === 'idle' ||
      this.#replace === 'removed' ||
      (state === 'finished' && !this.#fills() && !this.#scroll())
    )
      liveAnimations.delete(this);
    else liveAnimations.add(this);
    this.#sync();
  }
  #replaceOlder() {
    const target = effects.get(this.#effect)?.target,
      covered = new Set();
    if (!target) return;
    for (const animation of [...liveAnimations]
      .filter(
        animation =>
          animation.effect && effects.get(animation.effect).target === target && replaceable(animation)
      )
      .sort((a, b) => animationOrder(b) - animationOrder(a))) {
      const names = effects.get(animation.effect).frames.flatMap(frame => frame.props.map(([name]) => name));
      if (names.every(name => covered.has(name))) {
        animation.#replace = 'removed';
        liveAnimations.delete(animation);
        animation.#sync();
        animation.#fire('remove', animation.#now());
      } else for (const name of names) covered.add(name);
    }
  }
  #sync(force) {
    const effect = this.#effect && effects.get(this.#effect),
      own =
        effect?.pseudo?.startsWith('::view-transition') &&
        effect.target === document.documentElement &&
        transition?._pseudos?.get(effect.pseudo),
      target = own ? { _id: own } : effect?.target,
      time = this.#current(),
      scroll = this.#scroll();
    if (
      !target ||
      (!own && effect.pseudo !== null && effect.pseudo !== '::before' && effect.pseudo !== '::after') ||
      (scroll ? this.#start === null && this.#hold === null : time === null) ||
      (!force &&
        (this.#replace === 'removed' || (this.playState === 'finished' && !this.#fills() && !scroll)))
    ) {
      if (this.#synced !== null) {
        this.#synced = null;
        call('dom.animation', this.#id, -1, null);
      }
      return;
    }
    // As in Chrome, `auto` fills the range of a scroll timeline.
    const { timing } = effect,
      duration =
        timing.duration === 'auto'
          ? scroll && timing.iterations > 0
            ? 1000 / timing.iterations
            : 0
          : Math.min(timing.duration, 1e12),
      sent = this.#synced === target._id && this.#sent === effect.frames;
    this.#synced = target._id;
    this.#sent = effect.frames;
    call('dom.animation', this.#id, target._id, {
      frames: sent
        ? undefined
        : effect.frames.map(frame => [
            frame.computed,
            frame.props.map(([name, value]) => `${name}:${value}`).join(';'),
            frame.easing
          ]),
      timing: [
        timing.delay,
        timing.endDelay,
        duration,
        timing.iterations === Infinity ? -1 : timing.iterations,
        timing.iterationStart
      ],
      direction: timing.direction,
      fill: timing.fill === 'auto' ? 'none' : timing.fill,
      easing: timing.easing,
      composite: effect.composite,
      pseudo: own ? null : effect.pseudo,
      time,
      rate: this.#start !== null && this.#hold === null && this.#now() !== null ? this.#rate : null,
      scroll: scroll && [scroll._at?._id ?? -1, scroll._spec, ...this.#range, this.#start]
    });
    // Scrolls move the state of scroll-driven animations, like `finished`.
    if (scroll && !scrollWatch) {
      scrollWatch = true;
      addEventListener(
        'scroll',
        () => {
          for (const animation of liveAnimations)
            if (animation.timeline instanceof ScrollTimeline) retimed(animation);
        },
        { capture: true, passive: true }
      );
    }
  }
}
for (const name of ['finish', 'cancel', 'remove']) handler(Animation.prototype, name);
const cssAnimations = new Map(),
  cssData = new WeakMap(),
  cssToken = Symbol();
class CSSAnimation extends Animation {
  constructor(token) {
    if (token !== cssToken) throw new TypeError('Illegal constructor');
    super();
  }
  get animationName() {
    return cssData.get(this).name;
  }
}
class CSSTransition extends Animation {
  constructor(token) {
    if (token !== cssToken) throw new TypeError('Illegal constructor');
    super();
  }
  get transitionProperty() {
    return cssData.get(this).name;
  }
}
// Like Chrome, the time of a finished scroll-driven CSS animation stays at its end.
const cssScrollTime = (animation, data) => {
  const [time] = scrollTimes(animation.timeline, data.scroll[1], data.scroll[2]),
    { timing } = effects.get(data.effect);
  return time && data.state === 'finished'
    ? unitValue(
        Math.min(
          time.value,
          timing.delay + timing.duration * timing.iterations > 0 ? animation._length() : 0
        ),
        'percent'
      )
    : time;
};
const cssReset = data => {
  data.settled = false;
  data.finished = new Promise((resolve, reject) => {
    data.resolve = resolve;
    data.reject = reject;
  });
  data.finished.catch(() => {});
};
const cssSettle = (animation, done) => {
  const data = cssData.get(animation);
  if (data.settled) return false;
  data.settled = true;
  if (done) data.resolve(animation);
  else data.reject(new DOMException('The animation was canceled', 'AbortError'));
  const currentTime = done ? data.time : null,
    timelineTime = timelineNow();
  setTimeout(() =>
    animation.dispatchEvent(
      new AnimationPlaybackEvent(done ? 'finish' : 'cancel', { currentTime, timelineTime })
    )
  );
  data.ended = done;
  if (!done) data.state = 'idle';
  if (!done || !['forwards', 'both'].includes(effects.get(data.effect).timing.fill))
    cssAnimations.delete(data.serial);
  return true;
};
const cssState = animation => {
  const data = cssData.get(animation),
    target = data.effect.target;
  if (data.state !== 'idle') {
    const entry =
      target && call('dom.cssAnimations', data.node, false, true).find(entry => entry[0] === data.serial);
    if (entry) Object.assign(data, { time: entry[4], state: entry[5] });
    else
      Object.assign(
        data,
        data.ended
          ? { time: computedTiming(effects.get(data.effect).timing, null, 1).endTime, state: 'finished' }
          : { time: null, state: 'idle' }
      );
  }
  return data;
};
const cssControl = (animation, action, time = 0) => {
  const data = cssData.get(animation);
  if (call('dom.cssControl', data.serial, action, time)) cssState(animation);
  return data;
};
const cssEvent = (type, id, data) => {
  const kind = type.startsWith('animation') ? 'animation' : 'transition',
    name = kind === 'animation' ? data.animationName : data.propertyName;
  if (!/(end|cancel)$/.test(type)) return false;
  let settled = false;
  for (const animation of cssAnimations.values()) {
    const own = cssData.get(animation);
    if (
      own.kind === kind &&
      own.name === name &&
      own.node === id &&
      (own.effect.pseudoElement ?? '') === (data.pseudoElement ?? '')
    )
      settled = cssSettle(animation, type.endsWith('end')) || settled;
  }
  return settled;
};
for (const Type of [CSSAnimation, CSSTransition])
  Object.defineProperties(Type.prototype, {
    effect: {
      get() {
        return cssData.get(this).effect;
      },
      set() {},
      configurable: true
    },
    timeline: {
      get() {
        const data = cssData.get(this);
        if (!data.scroll) return documentTimeline;
        const state = scrollState({ _at: data.effect.target, _spec: data.scroll[0] });
        return state?.length > 5
          ? (data.timeline ??= new (state[6] >= 0 ? ViewTimeline : ScrollTimeline)(
              null,
              timelineToken,
              data.effect.target,
              data.scroll[0]
            ))
          : null;
      },
      set() {},
      configurable: true
    },
    rangeStart: {
      get() {
        return rangeOf(cssData.get(this).scroll?.[1] ?? 'normal');
      },
      configurable: true
    },
    _length: {
      value() {
        const data = cssData.get(this),
          timeline = data.scroll && this.timeline,
          state = timeline && scrollState(timeline, data.scroll[1], data.scroll[2]);
        return timeline ? (state?.[4] == null ? 100 : state[4] - state[3]) : null;
      },
      configurable: true
    },
    rangeEnd: {
      get() {
        return rangeOf(cssData.get(this).scroll?.[2] ?? 'normal');
      },
      configurable: true
    },
    currentTime: {
      get() {
        const data = cssState(this),
          timeline = data.scroll && this.timeline;
        return data.scroll
          ? data.state === 'idle'
            ? null
            : timeline
              ? cssScrollTime(this, data)
              : scrollState({ _at: data.effect.target, _spec: data.scroll[0] })?.[1] === 0
                ? 0
                : null
          : data.time;
      },
      set(value) {
        if (value == null) throw new TypeError('The current time cannot be null');
        cssControl(this, 'seek', finite(value));
      },
      configurable: true
    },
    startTime: {
      get() {
        const data = cssState(this),
          timeline = data.scroll && this.timeline;
        return data.scroll
          ? timeline && unitValue(scrollState(timeline, data.scroll[1], data.scroll[2])?.[3] ?? 0, 'percent')
          : data.state === 'running'
            ? timelineNow() - data.time
            : null;
      },
      set(value) {
        if (value != null) cssControl(this, 'seek', timelineNow() - finite(value));
      },
      configurable: true
    },
    playState: {
      get() {
        return cssState(this).state;
      },
      configurable: true
    },
    pending: {
      get() {
        return false;
      },
      configurable: true
    },
    ready: {
      get() {
        return (cssData.get(this).ready ??= Promise.resolve(this));
      },
      configurable: true
    },
    finished: {
      get() {
        return cssData.get(this).finished;
      },
      configurable: true
    },
    playbackRate: {
      get() {
        return 1;
      },
      set(value) {
        if (finite(value) !== 1)
          throw new DOMException('CSS animations and transitions play at rate 1', 'NotSupportedError');
      },
      configurable: true
    },
    replaceState: {
      get() {
        return 'active';
      },
      configurable: true
    },
    updatePlaybackRate: {
      value(value) {
        this.playbackRate = value;
      },
      writable: true,
      configurable: true
    },
    reverse: {
      value() {
        throw new DOMException('CSS animations and transitions cannot play in reverse', 'NotSupportedError');
      },
      writable: true,
      configurable: true
    },
    persist: { value() {}, writable: true, configurable: true },
    play: {
      value() {
        const data = cssData.get(this);
        if (data.settled && data.state !== 'idle') {
          cssReset(data);
          data.ended = false;
        }
        cssAnimations.set(data.serial, this);
        cssControl(this, 'play');
      },
      writable: true,
      configurable: true
    },
    pause: {
      value() {
        cssControl(this, 'pause');
      },
      writable: true,
      configurable: true
    },
    finish: {
      value() {
        const { activeDuration } = cssData.get(this).effect.getComputedTiming();
        if (activeDuration === Infinity)
          throw new DOMException('Cannot finish an endless animation', 'InvalidStateError');
        cssControl(this, 'finish');
      },
      writable: true,
      configurable: true
    },
    cancel: {
      value() {
        if (cssState(this).state === 'idle') return;
        cssControl(this, 'cancel');
        cssSettle(this, false);
      },
      writable: true,
      configurable: true
    },
    commitStyles: {
      value() {
        const target = cssData.get(this).effect.target;
        if (boxless(target)) throw new DOMException('Target element is not rendered.', 'InvalidStateError');
        const computed = getComputedStyle(target);
        for (const frame of effects.get(cssData.get(this).effect).frames)
          for (const [name] of frame.props) target.style.setProperty(name, computed.getPropertyValue(name));
      },
      writable: true,
      configurable: true
    }
  });
const cssOf = (node, subtree) => {
  // Animations and transitions start when styles change, which the layout pass applies. Without a
  // style that can start one, the styles alone answer.
  let found = call('dom.cssAnimations', node._id, subtree, subtree, true);
  if (found === null) {
    layout();
    found = call('dom.cssAnimations', node._id, subtree, subtree, false);
  }
  const list = found.map(
    ([serial, id, kind, name, time, state, timing, direction, fill, easing, frames, pseudo, scroll]) => {
      let animation = cssAnimations.get(serial);
      if (!animation) {
        animation = new (kind === 'animation' ? CSSAnimation : CSSTransition)(cssToken);
        const keyframes = [];
        for (const [offset, property, value, ease] of frames) {
          let frame = keyframes.find(frame => frame.offset === offset && frame.easing === ease);
          if (!frame) keyframes.push((frame = { offset, easing: ease }));
          frame[camelName(property)] = value;
        }
        keyframes.sort((a, b) => a.offset - b.offset);
        const own = transitionNodes.get(id);
        const effect = new KeyframeEffect(own ? document.documentElement : wrap(id), keyframes, {
          delay: timing[0],
          endDelay: timing[1],
          duration: timing[2],
          iterations: timing[3] < 0 ? Infinity : timing[3],
          iterationStart: timing[4],
          direction,
          fill,
          easing,
          pseudoElement: own ?? (pseudo || null)
        });
        effects.get(effect).animation = animation;
        const data = { serial, kind, name, effect, scroll, node: id };
        cssReset(data);
        cssData.set(animation, data);
        cssAnimations.set(serial, animation);
      }
      Object.assign(cssData.get(animation), { time, state });
      return animation;
    }
  );
  if (node._id === 0) {
    const live = new Set(list);
    for (const [serial, animation] of cssAnimations) if (!live.has(animation)) cssAnimations.delete(serial);
  }
  const pseudos = transition
    ? list.filter(animation => transitionNodes.has(cssData.get(animation).node))
    : [];
  if (!pseudos.length) return list;
  const rest = list.filter(animation => !pseudos.includes(animation)),
    root = document.documentElement._id;
  pseudos.sort(
    (a, b) =>
      transitionOrder(transition, cssData.get(a).node) - transitionOrder(transition, cssData.get(b).node)
  );
  rest.splice(rest.findLastIndex(animation => cssData.get(animation).node === root) + 1, 0, ...pseudos);
  return rest;
};
const animationsOf = test =>
  [...liveAnimations]
    .filter(
      animation =>
        (animation.playState !== 'finished' || filling(animation)) &&
        animation.effect &&
        test(effects.get(animation.effect))
    )
    .sort((a, b) => animationOrder(a) - animationOrder(b));
Object.defineProperties(Element.prototype, {
  animate: {
    value(keyframes, options) {
      const animation = new Animation(
        new KeyframeEffect(this, keyframes, options),
        options?.timeline === undefined ? documentTimeline : options.timeline
      );
      if (options?.id !== undefined) animation.id = String(options.id);
      if (options?.rangeStart !== undefined) animation.rangeStart = options.rangeStart;
      if (options?.rangeEnd !== undefined) animation.rangeEnd = options.rangeEnd;
      animation.play();
      return animation;
    },
    writable: true,
    configurable: true
  },
  getAnimations: {
    value(options) {
      const subtree = !!options?.subtree;
      const css = cssOf(this, subtree);
      return [
        ...(subtree ? cssIn(css, this.getRootNode()) : css),
        ...animationsOf(
          ({ target, pseudo }) =>
            (target === this && (!pseudo || subtree)) || (subtree && !!target && this.contains(target))
        )
      ];
    },
    writable: true,
    configurable: true
  }
});
// The native walk goes into shadow trees, so the cache keeps their animations. getAnimations() lists one tree only.
const cssIn = (list, root) =>
  list.filter(animation => {
    const { node } = cssData.get(animation);
    return (transitionNodes.has(node) ? document : wrap(node).getRootNode()) === root;
  });
const treeAnimations = root => [
  ...cssIn(cssOf(root, true), root),
  ...animationsOf(({ target }) => !!target?.isConnected && target.getRootNode() === root)
];
Object.defineProperty(ShadowRoot.prototype, 'getAnimations', {
  value() {
    return treeAnimations(this);
  },
  writable: true,
  configurable: true
});
Object.defineProperties(Document.prototype, {
  timeline: {
    get() {
      return documentTimeline;
    },
    configurable: true
  },
  getAnimations: {
    value() {
      return treeAnimations(this);
    },
    writable: true,
    configurable: true
  }
});
Object.assign(globalThis, {
  Animation,
  AnimationEffect,
  KeyframeEffect,
  AnimationTimeline,
  DocumentTimeline,
  ScrollTimeline,
  ViewTimeline,
  AnimationPlaybackEvent,
  CSSAnimation,
  CSSTransition
});
internal.__appsHandlers(Animation.prototype, ['finish', 'cancel', 'remove']);
