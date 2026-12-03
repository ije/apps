// View transitions. The pseudo-elements are nodes under the root that the DOM tree doesn't link, so only styles, frames
// and the animation APIs see them. Attributes named like properties give them the styles of the transition. While
// a transition runs, the root holds its types in `:vt`.
let transition = null;
const transitionNodes = new Map();
const deferred = () => {
  const out = {};
  out.promise = new Promise((resolve, reject) => Object.assign(out, { resolve, reject }));
  return out;
};
const transitionTypes = () => {
  const root = document.documentElement;
  if (root) {
    if (transition) op(4, root._id, ':vt', [...transition._types].join(' '));
    else op(5, root._id, ':vt');
  }
};
class ViewTransitionTypeSet {
  #set = new Set();
  constructor(types) {
    for (const type of types) this.#set.add(type);
  }
  get size() {
    return this.#set.size;
  }
  has(value) {
    return this.#set.has(String(value));
  }
  add(value) {
    this.#set.add(String(value));
    if (transition?._types === this) transitionTypes();
    return this;
  }
  delete(value) {
    const found = this.#set.delete(String(value));
    if (transition?._types === this) transitionTypes();
    return found;
  }
  clear() {
    this.#set.clear();
    if (transition?._types === this) transitionTypes();
  }
  forEach(fn, self) {
    this.#set.forEach(value => fn.call(self, value, value, this));
  }
  keys() {
    return this.#set.values();
  }
  values() {
    return this.#set.values();
  }
  entries() {
    return this.#set.entries();
  }
  [Symbol.iterator]() {
    return this.#set.values();
  }
  get [Symbol.toStringTag]() {
    return 'ViewTransitionTypeSet';
  }
}
// `_phase` goes capture, captured, update, animate, done. A skip goes to done from any phase.
class ViewTransition {
  constructor(token, update, types) {
    if (token !== cssToken) throw new TypeError('Illegal constructor');
    Object.assign(this, {
      _update: update,
      _phase: 'capture',
      _called: false,
      _done: deferred(),
      _ready: deferred(),
      _finished: deferred(),
      _types: new ViewTransitionTypeSet(types),
      _vt: 0,
      _old: null,
      _new: null,
      _pseudos: new Map()
    });
  }
  get updateCallbackDone() {
    return this._done.promise;
  }
  get ready() {
    return this._ready.promise;
  }
  get finished() {
    return this._finished.promise;
  }
  get types() {
    return this._types;
  }
  skipTransition() {
    skipTransition(this, new DOMException('Transition was skipped. skipTransition() called', 'AbortError'));
  }
}
// Chrome lists the animations of the groups last to first, then those of the images of each name, the new before the
// old. It cancels them last name first, the old before the new and the group.
const transitionOrder = (t, id, cancel) => {
  const pseudo = transitionNodes.get(id),
    [, kind, name] = /^::view-transition-?([a-z-]*)\((.*)\)$/.exec(pseudo) ?? [, '', ''];
  const names = [...t._pseudos.keys()].filter(key => key.startsWith('::view-transition-group(')),
    at = names.indexOf(`::view-transition-group(${name})`);
  const rank = ['new', 'old', 'image-pair', 'group'].indexOf(kind);
  return cancel ? at * 4 + 3 - [1, 0, 2, 3][rank] : kind === 'group' ? -at : names.length + at * 4 + rank;
};
// A pseudo-element that doesn't exist gets the styles that the rules give it, from a node in a hidden box.
const standIn = pseudo => {
  const [, kind, name = '*', classes = ''] =
    /^::view-transition(-group|-image-pair|-old|-new)?(?:\(([^).]*)\.?([^)]*)\))?$/.exec(pseudo) ?? [];
  const root = document.documentElement;
  if ((kind === undefined && pseudo !== '::view-transition') || !root || (kind && (name === '*' || classes)))
    return null;
  const hidden = create('::view-transition'),
    id = create('::view-transition' + (kind ?? ''));
  op(4, hidden, 'display', 'none');
  if (name !== '*') op(4, id, 'name', name);
  if (classes) op(4, id, 'class', classes.replaceAll('.', ' '));
  op(2, hidden, id, -1);
  op(2, root._id, hidden, -1);
  const values = new Map(
    call('dom.computed', id, null, '').map(name => [name, call('dom.computed', id, name, '')])
  );
  op(3, root._id, hidden);
  detached = true;
  return declaration({ computed: name => values.get(name) ?? '', names: () => [...values.keys()] });
};
const callUpdate = t => {
  if (t._called) return;
  t._called = true;
  let result;
  try {
    result = Promise.resolve(t._update?.());
  } catch (error) {
    result = Promise.reject(error);
  }
  result.then(
    () => t._done.resolve(),
    error => t._done.reject(error)
  );
};
const endTransition = (t, done) => {
  transition = null;
  transitionTypes();
  if (t._vt) {
    // As in Chrome, a skip cancels the animations, the last pseudo-elements first.
    const running = done
      ? []
      : call('dom.cssAnimations', t._vt, true, true, false).filter(
          entry => entry[2] === 'animation' && entry[5] !== 'finished'
        );
    running.sort((a, b) => transitionOrder(t, b[1], true) - transitionOrder(t, a[1], true));
    const root = document.documentElement,
      events = running.map(
        entry =>
          new AnimationEvent('animationcancel', {
            bubbles: true,
            animationName: entry[3],
            elapsedTime: Math.max(0, entry[4] - entry[6][0]) / 1000,
            pseudoElement: transitionNodes.get(entry[1])
          })
      );
    op(3, root._id, t._vt);
    detached = true;
    for (const event of events) dispatch(root, trusted(event));
  }
  for (const id of t._pseudos.values()) transitionNodes.delete(id);
  call('dom.viewTransition', 'end');
};
const skipTransition = (t, reason) => {
  if (t._phase === 'done') return;
  if (!t._called) setTimeout(() => callUpdate(t));
  if (transition === t) endTransition(t, false);
  t._phase = 'done';
  t._ready.reject(reason);
  t._done.promise.then(
    () => t._finished.resolve(),
    error => t._finished.reject(error)
  );
};
// The captured elements in tree order, or the first name that two of them have.
const transitionNames = () => {
  const names = new Map();
  for (const [id, name, classes] of call('dom.viewTransition', 'names')) {
    const key = name === 'match-element' ? '-ua-match-element-' + id : name;
    if (names.has(key)) return key;
    const element = wrap(id),
      root = element === document.documentElement,
      rect = root ? null : element.getBoundingClientRect();
    names.set(key, {
      id,
      root,
      classes: classes === 'none' ? '' : classes,
      box: root ? [0, 0, innerWidth, innerHeight] : [rect.x, rect.y, rect.width, rect.height]
    });
  }
  return names;
};
const duplicate = step =>
  new DOMException('Transition was aborted because of invalid state. ' + step, 'InvalidStateError');
const capture = (mode, names, images) => {
  const list = [...names.values()];
  call(
    'dom.viewTransition',
    'capture',
    mode,
    list.find(entry => entry.root)?.id ?? null,
    list.filter(entry => !entry.root).map(entry => entry.id),
    images
  );
};
// The frame after this draws the page as it is and captures the named elements.
const captureOld = t => {
  t._phase = 'captured';
  const names = transitionNames();
  if (typeof names === 'string') return skipTransition(t, duplicate('Snapshot capture failed'));
  capture(1, (t._old = names), []);
};
// Frames wait while the update callback runs.
const runUpdate = t => {
  t._phase = 'update';
  call('dom.viewTransition', 'suppress');
  const timer = setTimeout(
    () =>
      skipTransition(
        t,
        new DOMException('Transition was aborted because of timeout in DOM update', 'TimeoutError')
      ),
    4000
  );
  callUpdate(t);
  t._done.promise.then(
    () => {
      clearTimeout(timer);
      if (transition === t) captureNew(t);
    },
    error => {
      clearTimeout(timer);
      skipTransition(t, error);
    }
  );
};
const captureNew = t => {
  const names = (t._new = transitionNames());
  if (typeof names === 'string') return skipTransition(t, duplicate('Animation start failed'));
  const images = [],
    box = ([x, y, width, height], prefix = '') => [
      [prefix + 'width', width + 'px'],
      [prefix + 'height', height + 'px'],
      [prefix + 'transform', `matrix(1, 0, 0, 1, ${x}, ${y})`]
    ];
  const node = (kind, parent, name, classes, styles) => {
    const id = create('::view-transition' + kind),
      pseudo = name === null ? '::view-transition' : `::view-transition${kind}(${name})`;
    for (const [key, value] of [['name', name], ['class', classes], ...styles])
      if (value) op(4, id, key, value);
    op(2, parent, id, -1);
    t._pseudos.set(pseudo, id);
    transitionNodes.set(id, pseudo);
    return id;
  };
  const vt = (t._vt = node('', document.documentElement._id, null, '', []));
  for (const name of new Set([...t._old.keys(), ...names.keys()])) {
    const before = t._old.get(name),
      after = names.get(name),
      both = before && after,
      classes = (after ?? before).classes,
      blend = both ? ', -ua-mix-blend-mode-plus-lighter' : '';
    const group = node('-group', vt, name, classes, [
      ...box((after ?? before).box),
      ...(both
        ? [...box(before.box, '--ua-'), ['animation-name', '-ua-view-transition-group-anim-' + name]]
        : [])
    ]);
    const pair = node('-image-pair', group, name, classes, both ? [['isolation', 'isolate']] : []);
    if (before)
      images.push(
        node('-old', pair, name, classes, [['animation-name', '-ua-view-transition-fade-out' + blend]]),
        2 ** 40 + before.id,
        before.box[2],
        before.box[3]
      );
    if (after)
      images.push(
        node('-new', pair, name, classes, [['animation-name', '-ua-view-transition-fade-in' + blend]]),
        after.id + 2 ** 41,
        after.box[2],
        after.box[3]
      );
  }
  op(9, vt, 1);
  capture(2, names, images);
  t._phase = 'animate';
  t._ready.resolve();
  watchTransition(t);
};
// The transition ends when no animation of its pseudo-elements runs or waits, and skips when a captured element
// loses its box.
const watchTransition = t =>
  requestAnimationFrame(() => {
    if (transition !== t) return;
    const shown = new Set(call('dom.viewTransition', 'names').map(entry => entry[0]));
    if ([...t._new.values()].some(entry => !shown.has(entry.id)))
      return skipTransition(
        t,
        new DOMException('Transition was aborted because of invalid state', 'InvalidStateError')
      );
    let found = call('dom.cssAnimations', t._vt, true, true, true);
    if (found === null) {
      layout();
      found = call('dom.cssAnimations', t._vt, true, true, false);
    }
    const busy = state => state === 'running' || state === 'paused';
    if (
      found.some(entry => busy(entry[5])) ||
      [...liveAnimations].some(
        animation =>
          effects.get(animation.effect)?.pseudo?.startsWith('::view-transition') && busy(animation.playState)
      )
    )
      return watchTransition(t);
    endTransition(t, true);
    t._phase = 'done';
    t._finished.resolve();
  });
Object.defineProperties(Document.prototype, {
  startViewTransition: {
    value(options) {
      const update = typeof options === 'function' ? options : (options?.update ?? null),
        types = typeof options === 'object' ? options?.types : null;
      if (update !== null && typeof update !== 'function')
        throw new TypeError('The update callback is not a function');
      const t = new ViewTransition(cssToken, update, types == null ? [] : [...types].map(String));
      if (this !== document || !document.documentElement) {
        skipTransition(t, new DOMException('The document has no root', 'InvalidStateError'));
        return t;
      }
      if (transition)
        skipTransition(
          transition,
          new DOMException('Transition was skipped. New ViewTransition started', 'AbortError')
        );
      transition = t;
      transitionTypes();
      requestFrame();
      return t;
    },
    writable: true,
    configurable: true
  },
  activeViewTransition: {
    get() {
      return this === document ? transition : null;
    },
    configurable: true
  }
});
Object.assign(globalThis, { ViewTransition, ViewTransitionTypeSet });
