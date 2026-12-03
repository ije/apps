const animationFrames = new Map();
let animationFrameId = 0,
  animationTimer,
  frameRequested = false,
  framed = false;
internal.__appsAnimationFrame = () => {
  animationTimer = undefined;
  frameRequested = false;
  const now = performance.now(),
    callbacks = [...animationFrames];
  if (!framed) {
    framed = true;
    if (callbacks.length) host('dom.beforeFrame');
  }
  timelineTime = now;
  if (pendingAnimations.size) {
    const ready = [...pendingAnimations];
    pendingAnimations.clear();
    for (const animation of ready) readyAnimation(animation);
  }
  for (const [id, callback] of callbacks) {
    if (!animationFrames.delete(id)) continue;
    try {
      callback(now);
    } catch (error) {
      report(error);
    }
    // As in browsers, microtasks run after each callback.
    drainMicrotasks?.();
  }
  if (transition?._phase === 'capture') captureOld(transition);
  microtask(() => {
    timelineTime = null;
  });
};
// One request covers every callback until the next frame runs.
const requestFrame = () => {
  if (!frameRequested) {
    frameRequested = true;
    if (!host('dom.requestFrame') && animationTimer === undefined)
      animationTimer = setTimeout(internal.__appsAnimationFrame, 16);
  }
};
globalThis.requestAnimationFrame = fn => {
  if (typeof fn !== 'function') throw new TypeError('Expected an animation callback');
  const id = ++animationFrameId;
  animationFrames.set(id, fn);
  requestFrame();
  return id;
};
globalThis.cancelAnimationFrame = id => animationFrames.delete(id);
let timelineTime = null;
const timelineNow = () => {
  if (timelineTime === null) {
    timelineTime = performance.now();
    microtask(() => {
      timelineTime = null;
    });
  }
  return timelineTime;
};
class AnimationTimeline {
  constructor() {
    if (new.target === AnimationTimeline) throw new TypeError('Illegal constructor');
  }
  get currentTime() {
    return timelineNow();
  }
  get duration() {
    return null;
  }
}
class DocumentTimeline extends AnimationTimeline {
  #origin;
  constructor(options = {}) {
    super();
    this.#origin = Number(options?.originTime ?? 0);
  }
  get currentTime() {
    return timelineNow() - this.#origin;
  }
}
const documentTimeline = new DocumentTimeline();
// Scroll-driven timelines keep a node and a timeline of `animation-timeline` that Rust reads at it. Typed OM gives `CSSUnitValue`.
class UnitValue {
  #value;
  #unit;
  constructor(value, unit) {
    this.#value = value;
    this.#unit = unit;
  }
  get value() {
    return this.#value;
  }
  get unit() {
    return this.#unit;
  }
  toString() {
    return +this.#value.toPrecision(6) + (this.#unit === 'percent' ? '%' : this.#unit);
  }
}
const unitValue = (value, unit) =>
  new (typeof CSSUnitValue === 'function' ? CSSUnitValue : UnitValue)(value, unit);
const timelineToken = Symbol();
// The progress in the range, 1 at the end of the timeline, then the timeline, range start and range end in percent, the scroller, the subject and the axis.
const scrollState = (timeline, start = 'normal', end = 'normal') => {
  const at = timeline._at;
  if (!at?.isConnected) return null;
  layout();
  return call('dom.timeline', at._id, timeline._spec, start, end);
};
const axisOf = axis => {
  axis = String(axis ?? 'block');
  if (!['block', 'inline', 'x', 'y'].includes(axis)) throw new TypeError(`'${axis}' is not a valid axis`);
  return axis;
};
class ScrollTimeline extends AnimationTimeline {
  constructor(options = {}, token, at, spec) {
    super();
    if (token === timelineToken) {
      this._at = at;
      this._spec = spec;
      return;
    }
    const source = options?.source === undefined ? document.scrollingElement : options.source;
    this._axis = axisOf(options?.axis);
    this._at = source;
    this._spec =
      source === document.scrollingElement ? `scroll(root ${this._axis})` : `scroll(self ${this._axis})`;
  }
  get source() {
    const state = scrollState(this);
    return state ? (state[5] === 0 ? document.scrollingElement : wrap(state[5])) : (this._at ?? null);
  }
  get axis() {
    return this._axis ?? scrollState(this)?.[7] ?? 'block';
  }
  get currentTime() {
    const time = scrollState(this)?.[2];
    return time == null ? null : unitValue(time, 'percent');
  }
  get duration() {
    return unitValue(100, 'percent');
  }
  get [Symbol.toStringTag]() {
    return this instanceof ViewTimeline ? 'ViewTimeline' : 'ScrollTimeline';
  }
}
class ViewTimeline extends ScrollTimeline {
  constructor(options = {}, token, at, spec) {
    if (token === timelineToken) {
      super(options, token, at, spec);
      return;
    }
    super({ source: null });
    const inset =
      options?.inset == null
        ? 'auto'
        : Array.isArray(options.inset)
          ? options.inset.join(' ')
          : String(options.inset);
    this._axis = axisOf(options?.axis);
    this._at = options?.subject ?? null;
    this._spec = `view(${this._axis} ${inset})`;
    if (!call('dom.supports', 'animation-timeline', this._spec))
      throw new TypeError(`'${inset}' is not a valid inset`);
  }
  get subject() {
    const state = scrollState(this);
    return state && state[6] >= 0 ? wrap(state[6]) : (this._at ?? null);
  }
}
const rangeText = value =>
  value == null
    ? 'normal'
    : typeof value === 'object'
      ? `${value.rangeName === 'none' ? '' : (value.rangeName ?? '')} ${value.offset ?? ''}`.trim() ||
        'normal'
      : String(value);
const rangeOf = text => {
  if (text === 'normal') return text;
  const parts = text.split(' '),
    named = /^[a-z]/.test(parts[0]) && !parts[0].startsWith('calc'),
    offset = parts[named ? 1 : 0] ?? (named ? '0%' : ''),
    number = /^(-?[\d.]+)(%|px)$/.exec(offset);
  return {
    rangeName: named ? parts[0] : 'none',
    offset: number ? unitValue(Number(number[1]), number[2] === '%' ? 'percent' : 'px') : offset
  };
};
// The current and start times of a scroll-driven animation, in percent of its timeline.
const scrollTimes = (timeline, start, end) => {
  const state = scrollState(timeline, start, end);
  return state?.[2] == null
    ? [null, null]
    : [unitValue(state[2] - state[3], 'percent'), unitValue(state[3], 'percent'), state];
};
const easings = new Map();
const easingOf = value => {
  value = String(value).trim();
  if (easings.has(value)) return value;
  // `dom.supports` accepts a list for `animation-timing-function`, so commas outside functions must be
  // rejected here.
  if (
    !value ||
    value.replace(/\([^)]*\)/g, '').includes(',') ||
    !call('dom.supports', 'animation-timing-function', value)
  )
    throw new TypeError(`'${value}' is not a valid easing`);
  if (easings.size > 256) easings.clear();
  easings.set(value, true);
  return value;
};
const finite = value => {
  const number = Number(value);
  if (!Number.isFinite(number)) throw new TypeError('The provided double value is non-finite');
  return number;
};
const defaultTiming = {
  delay: 0,
  endDelay: 0,
  fill: 'auto',
  iterationStart: 0,
  iterations: 1,
  duration: 'auto',
  direction: 'normal',
  easing: 'linear'
};
const timingChoices = {
  fill: ['none', 'forwards', 'backwards', 'both', 'auto'],
  direction: ['normal', 'reverse', 'alternate', 'alternate-reverse']
};
const timingOf = (input, base) => {
  const timing = { ...base };
  if (input == null) return timing;
  if (typeof input !== 'object') throw new TypeError('Expected timing options');
  for (const key of Object.keys(defaultTiming)) {
    const raw = input[key];
    if (raw === undefined) continue;
    let value;
    if (timingChoices[key]) {
      value = String(raw);
      if (!timingChoices[key].includes(value)) throw new TypeError(`'${value}' is not a valid ${key}`);
    } else if (key === 'easing') value = easingOf(raw);
    else if (key === 'duration' && typeof raw === 'string') {
      if (raw !== 'auto') throw new TypeError(`'${raw}' is not a valid duration`);
      value = raw;
    } else {
      value = Number(raw);
      if (
        Number.isNaN(value) ||
        (key !== 'iterations' && key !== 'duration' && !Number.isFinite(value)) ||
        ((key === 'iterations' || key === 'duration' || key === 'iterationStart') && value < 0)
      )
        throw new TypeError(`${raw} is not a valid ${key}`);
    }
    timing[key] = value;
  }
  return timing;
};
const computedTiming = (timing, local, rate) => {
  const duration = timing.duration === 'auto' ? 0 : timing.duration,
    fill = timing.fill === 'auto' ? 'none' : timing.fill;
  const activeDuration = duration === 0 || timing.iterations === 0 ? 0 : duration * timing.iterations,
    endTime = Math.max(timing.delay + activeDuration + timing.endDelay, 0);
  const result = {
    ...timing,
    duration,
    fill,
    activeDuration,
    endTime,
    localTime: local,
    progress: null,
    currentIteration: null
  };
  if (local === null) return result;
  const start = Math.max(Math.min(timing.delay, endTime), 0),
    stop = Math.max(Math.min(timing.delay + activeDuration, endTime), 0);
  const before = local < start || (rate < 0 && local === start),
    after = !before && (local > stop || (rate >= 0 && local === stop));
  if (
    (before && fill !== 'backwards' && fill !== 'both') ||
    (after && fill !== 'forwards' && fill !== 'both')
  )
    return result;
  const active = Math.max(Math.min(local - timing.delay, activeDuration), 0);
  const overall =
    timing.iterationStart + (duration === 0 ? (before ? 0 : timing.iterations) : active / duration);
  let simple = Number.isFinite(overall) ? overall % 1 : timing.iterationStart % 1;
  if (simple === 0 && !before && active === activeDuration && timing.iterations !== 0 && overall > 0)
    simple = 1;
  const iteration =
    after && timing.iterations === Infinity ? Infinity : Math.floor(overall) - (simple === 1 ? 1 : 0);
  const reverse =
    timing.direction === 'reverse' ||
    (timing.direction === 'alternate' && iteration % 2 === 1) ||
    (timing.direction === 'alternate-reverse' && iteration % 2 === 0);
  const directed = reverse ? 1 - simple : simple;
  return Object.assign(result, {
    progress:
      timing.easing === 'linear'
        ? directed
        : call('dom.easing', timing.easing, directed, (before && !reverse) || (after && reverse)),
    currentIteration: iteration
  });
};
const frameKeys = new Set(['offset', 'easing', 'composite']);
const keyframesOf = input => {
  if (input == null) return [];
  if (typeof input !== 'object') throw new TypeError('Keyframes must be an object or an array');
  let frames;
  if (typeof input[Symbol.iterator] === 'function') {
    frames = Array.from(input, frame => {
      if (frame === null || typeof frame !== 'object') throw new TypeError('A keyframe must be an object');
      return {
        offset: frame.offset == null ? null : Number(frame.offset),
        computed: null,
        easing: easingOf(frame.easing ?? 'linear'),
        composite: frame.composite == null ? 'auto' : String(frame.composite),
        props: Object.keys(frame)
          .filter(key => !frameKeys.has(key))
          .map(key => [styleName(key), String(frame[key])])
      };
    });
  } else {
    const points = [];
    for (const key of Object.keys(input)) {
      if (frameKeys.has(key)) continue;
      const values = Array.isArray(input[key]) ? input[key] : [input[key]];
      values.forEach((value, index) =>
        points.push([values.length === 1 ? 1 : index / (values.length - 1), styleName(key), String(value)])
      );
    }
    points.sort((a, b) => a[0] - b[0]);
    frames = [];
    for (const [offset, name, value] of points) {
      const last = frames[frames.length - 1];
      if (last?.computed === offset) last.props.push([name, value]);
      else
        frames.push({
          offset: null,
          computed: offset,
          easing: 'linear',
          composite: 'auto',
          props: [[name, value]]
        });
    }
    const list = (value, map) =>
      value === undefined ? [] : Array.isArray(value) ? value.map(map) : [map(value)];
    list(input.offset, value => (value == null ? null : Number(value))).forEach((offset, index) => {
      if (frames[index]) frames[index].offset = offset;
    });
    const eases = list(input.easing, easingOf),
      composites = list(input.composite, String);
    frames.forEach((frame, index) => {
      if (eases.length) frame.easing = eases[index % eases.length];
      if (composites.length) frame.composite = composites[index % composites.length];
    });
  }
  let previous = -Infinity;
  for (const { offset } of frames) {
    if (offset === null) continue;
    if (!(offset >= 0 && offset <= 1)) throw new TypeError('Keyframe offsets must be between 0 and 1');
    if (offset < previous) throw new TypeError('Keyframe offsets must be in order');
    previous = offset;
  }
  const known = frames.map(frame => frame.offset ?? frame.computed);
  if (frames.length === 1) known[0] ??= 1;
  else if (frames.length) {
    known[0] ??= 0;
    known[frames.length - 1] ??= 1;
  }
  for (let index = 1; index < known.length; index++) {
    if (known[index] !== null) continue;
    let end = index;
    while (known[end] === null) end++;
    for (let step = index; step < end; step++)
      known[step] =
        known[index - 1] + ((known[end] - known[index - 1]) * (step - index + 1)) / (end - index + 1);
  }
  frames.forEach((frame, index) => {
    frame.computed = known[index];
  });
  return frames;
};
const camelName = name =>
  name.startsWith('--')
    ? name
    : name === 'float'
      ? 'cssFloat'
      : name.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
const effects = new WeakMap();
let retimed, animationOrder, replaceable, filling;
class AnimationEffect {
  constructor() {
    if (new.target === AnimationEffect) throw new TypeError('Illegal constructor');
  }
  getTiming() {
    return { ...effects.get(this).timing };
  }
  getComputedTiming() {
    const { timing, animation } = effects.get(this),
      length = animation?._length?.();
    if (length == null)
      return computedTiming(timing, animation?.currentTime ?? null, animation?.playbackRate ?? 1);
    // Like Chrome, times of a scroll-driven animation are parts of its range, and `auto` fills it.
    const scaled = { ...timing },
      total =
        timing.duration === 'auto' ? 0 : timing.delay + timing.duration * timing.iterations + timing.endDelay;
    if (total > 0 && total < Infinity)
      for (const key of ['delay', 'endDelay', 'duration']) scaled[key] *= length / total;
    else
      Object.assign(scaled, {
        delay: 0,
        endDelay: 0,
        duration: timing.iterations > 0 && timing.iterations < Infinity ? length / timing.iterations : 0
      });
    const out = computedTiming(scaled, animation.currentTime?.value ?? null, animation.playbackRate);
    for (const key of ['duration', 'activeDuration', 'endTime', 'localTime'])
      if (out[key] !== null) out[key] = unitValue(out[key], 'percent');
    return Object.assign(out, { delay: timing.delay, endDelay: timing.endDelay });
  }
  updateTiming(input = {}) {
    const effect = effects.get(this);
    effect.timing = timingOf(input, effect.timing);
    if (effect.animation) retimed(effect.animation);
  }
}
class KeyframeEffect extends AnimationEffect {
  constructor(target, keyframes, options) {
    super();
    if (target instanceof KeyframeEffect) {
      const source = effects.get(target);
      effects.set(this, {
        ...source,
        frames: source.frames.map(frame => ({ ...frame, props: [...frame.props] })),
        timing: { ...source.timing },
        animation: null
      });
      return;
    }
    if (target != null && !(target instanceof Element)) throw new TypeError('The target must be an element');
    const settings = typeof options === 'number' ? { duration: options } : (options ?? {});
    const composite = settings.composite ?? 'replace';
    if (!['replace', 'add', 'accumulate'].includes(composite))
      throw new TypeError(`'${composite}' is not a valid composite`);
    effects.set(this, {
      target: target ?? null,
      pseudo: settings.pseudoElement ?? null,
      frames: keyframesOf(keyframes),
      timing: timingOf(settings, defaultTiming),
      composite,
      animation: null
    });
  }
  get target() {
    return effects.get(this).target;
  }
  set target(target) {
    if (target != null && !(target instanceof Element)) throw new TypeError('The target must be an element');
    const effect = effects.get(this);
    effect.target = target ?? null;
    if (effect.animation) retimed(effect.animation);
  }
  get pseudoElement() {
    return effects.get(this).pseudo;
  }
  set pseudoElement(value) {
    const effect = effects.get(this);
    effect.pseudo = value == null ? null : String(value);
    if (effect.animation) retimed(effect.animation);
  }
  get composite() {
    return effects.get(this).composite;
  }
  set composite(value) {
    const effect = effects.get(this);
    if (['replace', 'add', 'accumulate'].includes(value)) {
      effect.composite = value;
      if (effect.animation) retimed(effect.animation);
    }
  }
  get iterationComposite() {
    return 'replace';
  }
  getKeyframes() {
    return effects.get(this).frames.map(frame => {
      const result = {
        offset: frame.offset,
        computedOffset: frame.computed,
        easing: frame.easing,
        composite: frame.composite
      };
      for (const [name, value] of frame.props) result[camelName(name)] = value;
      return result;
    });
  }
  setKeyframes(keyframes) {
    const effect = effects.get(this);
    effect.frames = keyframesOf(keyframes);
    if (effect.animation) retimed(effect.animation);
  }
}
