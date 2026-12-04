let observerOrder = 0;
class MutationObserver {
  constructor(callback) {
    if (typeof callback !== 'function') throw new TypeError('Expected a callback');
    this.callback = callback;
    this._order = ++observerOrder;
    this.targets = new Map();
    this.records = [];
    this._ref = null;
  }
  observe(target, options = {}) {
    if (!(target instanceof Node)) throw new TypeError('Expected a Node');
    const attributes =
        options.attributes ??
        (options.attributeOldValue !== undefined || options.attributeFilter !== undefined),
      characterData = options.characterData ?? options.characterDataOldValue !== undefined;
    if (!options.childList && !attributes && !characterData)
      throw new TypeError('The options must set childList, attributes or characterData');
    if (
      (!attributes && (options.attributeOldValue || options.attributeFilter)) ||
      (!characterData && options.characterDataOldValue)
    )
      throw new TypeError('Old values and filters need their kind of record');
    watch(
      this,
      target,
      {
        ...options,
        attributes,
        characterData,
        attributeFilter:
          options.attributeFilter === undefined ? undefined : Array.from(options.attributeFilter, String)
      },
      observers
    );
    if (this.targets.size > (this._limit ?? 64)) {
      for (const key of this.targets.keys()) if (!key.deref()) this.targets.delete(key);
      this._limit = Math.max(64, this.targets.size * 2);
    }
  }
  disconnect() {
    unwatchAll(this, observers);
    for (const rec of transients) {
      const at = rec.transient?.indexOf(this) ?? -1;
      if (at >= 0) rec.transient.splice(at, 2);
    }
    this.records = [];
  }
  takeRecords() {
    return this.records.splice(0);
  }
}
const intersectionObservers = new Set();
class IntersectionObserver {
  constructor(callback, options = {}) {
    if (typeof callback !== 'function') throw new TypeError('Expected a callback');
    this.callback = callback;
    this.root = options.root ?? null;
    if (this.root !== null && !(this.root instanceof Element || this.root instanceof Document))
      throw new TypeError('Expected an Element or Document root');
    const margins = String(options.rootMargin ?? '0px')
      .trim()
      .split(/\s+/)
      .map(value => {
        const match = /^([-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?)(px|%)?$/i.exec(value);
        if (!match || (!match[2] && +match[1] !== 0))
          throw new DOMException('Invalid rootMargin', 'SyntaxError');
        return [+match[1], match[2] === '%'];
      });
    if (margins.length > 4) throw new DOMException('Invalid rootMargin', 'SyntaxError');
    const [top, right = top, bottom = top, left = right] = margins;
    this._margins = [top, right, bottom, left];
    this.rootMargin = this._margins.map(([v, p]) => v + (p ? '%' : 'px')).join(' ');
    this.thresholds = [
      ...new Set(Array.isArray(options.threshold) ? options.threshold : [options.threshold ?? 0])
    ].sort((a, b) => a - b);
    if (this.thresholds.some(v => v < 0 || v > 1)) throw new RangeError('Invalid intersection threshold');
    this.targets = new Map();
    this.records = [];
    this._ref = null;
  }
  observe(target) {
    if (this.targets.has(target._m.ref)) return;
    watch(this, target, null, intersectionObservers);
    host('dom.observe', true);
  }
  unobserve(target) {
    unwatch(this, target, intersectionObservers);
  }
  disconnect() {
    unwatchAll(this, intersectionObservers);
    this.records = [];
  }
  takeRecords() {
    return this.records.splice(0);
  }
}
const resizeObservers = new Set();
const atomicTags = /^(img|svg|canvas|video|audio|iframe|embed|object|input|select|textarea|button|math)$/;
class ResizeObserver {
  constructor(callback) {
    if (typeof callback !== 'function') throw new TypeError('Expected a callback');
    this.callback = callback;
    this.targets = new Map();
    this._ref = null;
  }
  observe(target, options) {
    const box = String(options?.box ?? 'content-box');
    if (this.targets.has(target._m.ref) && (this._boxes ??= new WeakMap()).get(target) === box) return;
    (this._boxes ??= new WeakMap()).set(target, box);
    watch(this, target, null, resizeObservers);
    resizeSeen = '';
    host('dom.observe', true);
  }
  unobserve(target) {
    unwatch(this, target, resizeObservers);
  }
  disconnect() {
    unwatchAll(this, resizeObservers);
  }
}
const breakout =
  /^(b|big|blockquote|body|br|center|code|dd|div|dl|dt|em|embed|h[1-6]|head|hr|i|img|li|listing|menu|meta|nobr|ol|p|pre|ruby|s|small|span|strong|strike|sub|sup|table|tt|u|ul|var)$/;
const wrap = id => {
  let rec = records[id],
    node = rec?.ref?.deref();
  if (node || !rec) return node ?? null;
  const chain = [];
  for (; rec && !(node = rec.ref?.deref()); rec = rec.up) chain.push(rec);
  for (let i = chain.length; i--;) {
    const { id, tag, attrs } = chain[i],
      above = node,
      svg =
        tag === 'svg' ||
        (above instanceof SVGElement
          ? !integration.test(above.localName)
          : !!above?._svg &&
            !breakout.test(tag) &&
            !(tag === 'font' && (attrs.has('color') || attrs.has('face') || attrs.has('size'))));
    const Type =
      tag === '#document'
        ? Document
        : tag === '#fragment'
          ? DocumentFragment
          : tag === '#text'
            ? Text
            : tag === '#comment'
              ? Comment
              : tag === '#doctype'
                ? DocumentType
                : svg
                  ? tag === 'svg'
                    ? SVGSVGElement
                    : SVGElement
                  : (htmlTypes.get(tag) ?? HTMLElement);
    node = new Type(id, tag);
    if (above) hold(above, node);
  }
  return node;
};
let sweepAt = 0,
  cursor = 0,
  canary = new WeakRef({});
internal.__appsDomSweep = (force = false) => {
  scheduled = false;
  flush();
  if (force && !size && codes.length > 1024) codes = new Int32Array(1024);
  // Release removed, unwrapped trees next turn so row churn cannot fill the arena between sweeps.
  const collected = !canary.deref(),
    timed = force || collected || performance.now() >= sweepAt,
    dead = [];
  if (!timed && !detached) return;
  detached = false;
  if (collected) canary = new WeakRef({});
  if (timed) {
    sweepAt = performance.now() + 250;
    for (const [rec, set] of anchors) {
      for (const ref of set) if (!ref.deref()) set.delete(ref);
      if (!set.size) anchors.delete(rec);
    }
  }
  if (force || collected) cursor = 0;
  for (let budget = force || collected ? wrapped.length : timed ? 4096 : 0; budget-- && wrapped.length;) {
    if (cursor >= wrapped.length) cursor = 0;
    const rec = wrapped[cursor];
    if (rec.ref?.deref()) {
      cursor++;
      continue;
    }
    dead.push(rec.id);
    rec.ref = null;
    wrapped[cursor] = wrapped[wrapped.length - 1];
    wrapped.pop();
  }
  if (!dead.length && !registered.length && !changed) return;
  changed = false;
  for (const id of call('dom.release', dead, registered.splice(0))[1]) {
    const rec = records[id];
    if (!rec) continue;
    records[id] = undefined;
    const name = rec.attrs?.get('id');
    if (name) idDrop(name, rec);
  }
};
