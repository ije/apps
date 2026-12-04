class FontFace {
  constructor(family, source, descriptors = {}) {
    Object.assign(
      this,
      {
        family: String(family),
        style: 'normal',
        weight: 'normal',
        stretch: 'normal',
        unicodeRange: 'U+0-10FFFF',
        status: 'unloaded'
      },
      descriptors
    );
    this._source = source;
    this.loaded = new Promise((resolve, reject) => {
      this._resolve = resolve;
      this._reject = reject;
    });
    this.loaded.catch(() => {});
    if (typeof source !== 'string') this.load();
  }
  load() {
    if (this.status !== 'unloaded') return this.loaded;
    this.status = 'loading';
    (async () => {
      const source = this._source;
      let error = new DOMException('No supported font source', 'SyntaxError');
      for (const [kind, value] of typeof source === 'string'
        ? call('dom.fontSources', 0, source)
        : [['data', source]])
        try {
          if (kind === 'local') {
            if (call('dom.font', 0, this.family, value)) return this._done('loaded');
            throw new DOMException('Local font unavailable', 'NetworkError');
          }
          let bytes = value;
          if (kind === 'url') {
            const response = await fetch(value);
            if (!response.ok) throw new DOMException('Font request failed', 'NetworkError');
            bytes = await response.arrayBuffer();
          }
          call(
            'dom.font',
            0,
            this.family,
            ArrayBuffer.isView(bytes)
              ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength)
              : new Uint8Array(bytes),
            [this.unicodeRange, this.weight, this.style, this.stretch].map(String)
          );
          return this._done('loaded');
        } catch (caught) {
          error =
            kind === 'data' && !(caught instanceof DOMException)
              ? new DOMException(caught?.message, 'SyntaxError')
              : caught;
        }
      this._done('error', error);
    })();
    return this.loaded;
  }
  _done(status, error) {
    this.status = status;
    if (status === 'loaded') this._resolve(this);
    else if (status === 'error') this._reject(error);
  }
}
class FontFaceSet extends EventTarget {
  constructor() {
    super();
    this._faces = new Set();
    this._css = [];
  }
  _all() {
    const [added, css] = call('dom.fonts', 0);
    if (added) {
      stale = true;
      staleAt = geometry[2];
      version++;
    }
    this._css = css.map(([family, source, range, status, [weight, style, stretch]], i) => {
      let face = this._css[i];
      if (
        face?.family !== family ||
        face._source !== source ||
        (face.status !== status && face.status !== 'loading')
      ) {
        face = new FontFace(family, source, {
          ...(range && { unicodeRange: range }),
          ...(weight && { weight }),
          ...(style && { style }),
          ...(stretch && { stretch })
        });
        face._done(status, new DOMException('Font load failed', 'NetworkError'));
      }
      return face;
    });
    return [...this._css, ...this._faces];
  }
  add(face) {
    if (!(face instanceof FontFace)) throw new TypeError('Expected FontFace');
    this._faces.add(face);
    return this;
  }
  delete(face) {
    return this._faces.delete(face);
  }
  clear() {
    this._faces.clear();
  }
  has(face) {
    return this._all().includes(face);
  }
  get size() {
    return this._all().length;
  }
  values() {
    return this._all().values();
  }
  keys() {
    return this.values();
  }
  entries() {
    return this._all()
      .map(face => [face, face])
      .values();
  }
  forEach(fn, thisArg) {
    for (const face of this._all()) fn.call(thisArg, face, face, this);
  }
  [Symbol.iterator]() {
    return this.values();
  }
  get status() {
    return this._all().some(face => face.status === 'loading') ? 'loading' : 'loaded';
  }
  get ready() {
    return Promise.all(
      this._all().map(face => face.status === 'loading' && face.loaded.catch(() => {}))
    ).then(() => this);
  }
  _match(font, text) {
    const families = String(font)
        .replace(/^.*?\d+(?:\.\d+)?px\s+/, '')
        .split(',')
        .map(v => v.trim().replace(/^['"]|['"]$/g, '')),
      codes = [...String(text)].map(c => c.codePointAt(0)),
      faces = this._all().filter(face => families.includes(face.family));
    return [
      families,
      faces,
      faces.filter(face =>
        String(face.unicodeRange)
          .split(',')
          .some(range => {
            const [low, high = low] = range.trim().slice(2).split('-');
            return codes.some(
              code =>
                code >= parseInt(low.replace(/\?/g, '0'), 16) &&
                code <= parseInt(high.replace(/\?/g, 'f'), 16)
            );
          })
      )
    ];
  }
  load(font, text = ' ') {
    const [, , faces] = this._match(font, text);
    this.dispatchEvent(new Event('loading'));
    const result = Promise.all(faces.map(face => face.load()));
    result.then(
      () => this.dispatchEvent(new Event('loadingdone')),
      () => this.dispatchEvent(new Event('loadingerror'))
    );
    return result;
  }
  check(font, text = ' ') {
    const [families, faces, used] = this._match(font, text);
    return families.some(family =>
      faces.some(face => face.family === family)
        ? used.every(face => face.family !== family || face.status === 'loaded')
        : call('dom.fontCheck', 0, family)
    );
  }
}
Object.assign(globalThis, { FontFace, FontFaceSet });
document.fonts = new FontFaceSet();
globalThis.NodeFilter = {
  SHOW_ALL: 0xffffffff,
  SHOW_ELEMENT: 1,
  SHOW_ATTRIBUTE: 2,
  SHOW_TEXT: 4,
  SHOW_CDATA_SECTION: 8,
  SHOW_PROCESSING_INSTRUCTION: 64,
  SHOW_COMMENT: 128,
  SHOW_DOCUMENT: 256,
  SHOW_DOCUMENT_TYPE: 512,
  SHOW_DOCUMENT_FRAGMENT: 1024,
  FILTER_ACCEPT: 1,
  FILTER_REJECT: 2,
  FILTER_SKIP: 3
};
Object.defineProperties(globalThis, {
  innerWidth: { get: () => host('dom.viewport')[0] },
  innerHeight: { get: () => host('dom.viewport')[1] },
  devicePixelRatio: { get: () => host('dom.viewport')[2] }
});
class VisualViewport extends EventTarget {
  get width() {
    return viewSize()[0];
  }
  get height() {
    return viewSize()[1];
  }
  get scale() {
    return 1;
  }
  get offsetLeft() {
    return 0;
  }
  get offsetTop() {
    return 0;
  }
  get pageLeft() {
    return scrollX;
  }
  get pageTop() {
    return scrollY;
  }
}
globalThis.VisualViewport = VisualViewport;
globalThis.visualViewport = new VisualViewport();
const page = axis => ({ get: () => document.documentElement?.[axis] ?? 0, configurable: true });
Object.defineProperties(globalThis, {
  scrollX: page('scrollLeft'),
  scrollY: page('scrollTop'),
  pageXOffset: page('scrollLeft'),
  pageYOffset: page('scrollTop')
});
globalThis.scrollTo = globalThis.scroll = (left, top) => document.documentElement?.scrollTo(left, top);
globalThis.scrollBy = (left, top) => document.documentElement?.scrollBy(left, top);
globalThis.getSelection = () => selection;
globalThis.getComputedStyle = (node, pseudo = null) => {
  if (!(node instanceof Element)) throw new TypeError('Expected an element');
  let id = node._id,
    kind = pseudo == null ? '' : String(pseudo);
  if (kind.startsWith('::view-transition')) {
    const pseudo = kind.replace(/\s+/g, '').replace(/\([^)]*$/, '$&)'),
      own = node === document.documentElement && transition?._pseudos?.get(pseudo);
    if (own) {
      id = own;
      kind = '';
    } else {
      const style = standIn(pseudo);
      if (style) return style;
    }
  }
  let names = null;
  // Container queries need sizes, so the first read of a page lays it out like Chrome does.
  return declaration({
    computed: name => {
      if (timelineShorthand.test(name)) {
        const parts = (shorthands ?? loadShorthands()).get(name);
        return shorthandValue(
          name,
          parts.map(part => call('dom.computed', id, part, kind)),
          parts
        );
      }
      relayout(name);
      return call('dom.computed', id, name, kind);
    },
    names: () => (names ??= call('dom.computed', id, null, kind))
  });
};
const relayout = name => {
  if (
    !laid ||
    /^(width|height|min-|max-|margin|padding|inset|top|right|bottom|left|transform|perspective-origin|grid-template)/.test(
      name
    )
  )
    layout();
};
// CSS Typed OM: its globals make the classes of typed_om.js on first use.
const typedOM = globalThis.__appsTypedOM;
delete globalThis.__appsTypedOM;
let typedMade = null;
const typed = () =>
  (typedMade ??= (() => {
    const made = typedOM.make({
      property: name => {
        name = String(name);
        if (name.startsWith('--')) return name;
        name = name.toLowerCase();
        if (name.startsWith('-webkit-') && (cssAliases ??= new Set(call('dom.aliases'))).has(name))
          name = name.slice(8);
        return cssProperty(name) ? name : null;
      },
      // A custom property takes the text only when nothing of it was dropped.
      parse: (name, text) => {
        const parts = (shorthands ?? loadShorthands()).get(name),
          list = declare(name + ':' + text);
        return list.length &&
          list.every(
            entry =>
              !entry[2] &&
              (parts
                ? parts.includes(entry[0])
                : entry[0] === name &&
                  (!name.startsWith('--') || (entry[1] === text.trim() && list.length === 1)))
          )
          ? parts
            ? text.trim()
            : specified(name, list[0][1])
          : null;
      },
      layers,
      known: word => call('dom.keyword', word),
      supports: (name, text) => call('dom.supports', name, text),
      longhands: name => (shorthands ?? loadShorthands()).get(name),
      computed: (node, name) => {
        relayout(name);
        return call('dom.computed', node._id, name, '', true);
      },
      computedNames: node => call('dom.computed', node._id, null, '')
    });
    // A name that the page set or deleted keeps what the page gave it.
    for (const [target, values, enumerable] of [
      [globalThis, made.classes, false],
      [CSS, made.units, true]
    ])
      for (const [name, value] of Object.entries(values))
        if (typedGetters.has(Object.getOwnPropertyDescriptor(target, name)?.get))
          Object.defineProperty(target, name, { value, writable: true, enumerable, configurable: true });
    return made;
  })());
const typedGetters = new WeakSet(),
  styleMaps = new WeakMap(),
  computedMaps = new WeakMap();
const cached = (maps, owner, make) => {
  let map = maps.get(owner);
  if (!map) maps.set(owner, (map = make()));
  return map;
};
for (const [target, names, enumerable] of [
  [globalThis, typedOM.names, false],
  [CSS, typedOM.units, true]
])
  for (const name of names.split(/[ |]/)) {
    const get = () => (target === CSS ? typed().units : typed().classes)[name];
    typedGetters.add(get);
    Object.defineProperty(target, name, {
      get,
      set(value) {
        Object.defineProperty(target, name, { value, writable: true, enumerable, configurable: true });
      },
      enumerable,
      configurable: true
    });
  }
Object.defineProperty(Element.prototype, 'attributeStyleMap', {
  get() {
    return cached(styleMaps, this, () => typed().map(this));
  },
  enumerable: true,
  configurable: true
});
Object.defineProperty(CSSStyleRule.prototype, 'styleMap', {
  get() {
    return cached(styleMaps, this, () => typed().map(this));
  },
  enumerable: true,
  configurable: true
});
Element.prototype.computedStyleMap = function computedStyleMap() {
  return cached(computedMaps, this, () => typed().computed(this));
};
internal.__appsHandlers(FontFaceSet.prototype, ['loading', 'loadingdone', 'loadingerror']);
internal.__appsHandlers(VisualViewport.prototype, ['resize', 'scroll', 'scrollend']);
