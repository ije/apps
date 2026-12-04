const internal = globalThis.__appsInternal;
const host = globalThis.__appsDOM,
  eventState = globalThis.__appsEventState,
  droppedFiles = globalThis.__appsFiles,
  drainMicrotasks = globalThis.__appsDrain,
  microtask = queueMicrotask,
  json = JSON.parse;
delete globalThis.__appsDOM;
delete globalThis.__appsEventState;
delete globalThis.__appsFiles;
delete globalThis.__appsDrain;
// Flush dom.batch before any other host call that reads or changes the page. Replace shared noAttrs and noKids.
// Never mutate them.
class Attrs {
  constructor(list = []) {
    this.list = list;
  }
  get size() {
    return this.list.length / 2;
  }
  get(name) {
    const list = this.list;
    for (let i = 0; i < list.length; i += 2) if (list[i] === name) return list[i + 1];
  }
  has(name) {
    const list = this.list;
    for (let i = 0; i < list.length; i += 2) if (list[i] === name) return true;
    return false;
  }
  set(name, value) {
    const list = this.list;
    for (let i = 0; i < list.length; i += 2)
      if (list[i] === name) {
        list[i + 1] = value;
        return this;
      }
    list.push(name, value);
    return this;
  }
  delete(name) {
    const list = this.list;
    for (let i = 0; i < list.length; i += 2)
      if (list[i] === name) {
        list.splice(i, 2);
        return true;
      }
    return false;
  }
  keys() {
    return this.list.filter((_, i) => !(i & 1));
  }
  *[Symbol.iterator]() {
    const list = this.list;
    for (let i = 0; i < list.length; i += 2) yield [list[i], list[i + 1]];
  }
}
const noAttrs = new Attrs(),
  noKids = Object.freeze([]);
class Record {
  constructor(id, tag, text) {
    this.id = id;
    this.tag = tag;
    this.text = text;
    this.attrs = tag[0] === '#' ? null : noAttrs;
    this.up = null;
    this.kids = tag === '#text' || tag === '#comment' ? noKids : [];
    this.i = 0;
    this.shadow = null;
    this.host = null;
    this.ref = null;
    this.watched = false;
    this.transient = null;
  }
}
const records = [],
  texts = [];
let detached = false;
let scheduled = false,
  changed = false,
  pool = [],
  reserve = 32,
  codes = new Int32Array(1024),
  size = 0;
// The parsed page has no layout yet, so the first geometry read must lay it out.
// The layout count when the page last changed, or a script scrolled, since a layout. A layout after it, like the
// one of a frame, has the change.
let stale = true,
  staleAt,
  scrolled = false,
  scrolledAt,
  // The layout count when this task last read the scroll offsets. Only script scrolls move them during a task.
  scrollsRead = -1,
  laid = false,
  version = 0,
  shape = 0;
const rare = { base: 0, title: 0 };
let retrying = false;
let highlightShape = -1,
  highlightsQueued = false,
  looseRanges = 0;
const flush = () => {
  if (looseRanges && highlightShape !== shape) queueHighlights();
  if (!size) return;
  let errors;
  try {
    errors = host('dom.batch', texts.join(''), codes, size);
  } catch (error) {
    if (/Host is busy/.test(error?.message)) {
      if (!retrying) {
        retrying = true;
        setTimeout(() => {
          retrying = false;
          flush();
        });
      }
      return;
    }
    errors = [error?.message];
  }
  size = 0;
  texts.length = 0;
  if (!errors) return;
  for (const error of errors) console.error('DOM: ' + error);
  // Reload after failed batches: Rust can skip invalid writes. Preserve record identities because wrappers
  // reference them.
  const lists = [],
    seen = new Set();
  for (const rec of records)
    if (rec && !rec.up)
      try {
        lists.push(json(host('dom.tree', rec.id)));
      } catch {}
  if (!lists.length) return;
  version++;
  for (const rec of records) if (rec?.kids.length) rec.kids = [];
  shape++;
  slotEpoch++;
  ids.clear();
  for (const list of lists) {
    for (let i = 0; i < list.length;) {
      const id = list[i],
        tag = list[i + 2],
        end = i + 5 + 2 * list[i + 4],
        up = i ? records[list[i + 1]] : null;
      let rec = records[id];
      if (rec?.tag !== tag) {
        rec = records[id] = new Record(id, tag, list[i + 3]);
        if (tag.includes('-')) customTags.add(tag);
      } else rec.text = list[i + 3];
      if (rec.attrs) {
        rec.attrs = end > i + 5 ? new Attrs(list.slice(i + 5, end)) : noAttrs;
        const value = rec.attrs.get('id');
        if (value) idAdd(value, rec);
      }
      if (up) {
        rec.up = up;
        rec.i = up.kids.push(rec) - 1;
        seen.add(rec);
      }
      i = end;
    }
  }
  for (const rec of records)
    if (rec) {
      if (rec.up && !seen.has(rec)) rec.up = null;
      relist(rec);
    }
  wakeAll();
};
const drain = () => {
  scheduled = false;
  flush();
};
// Replace trailing lone high surrogates with U+FFFD before concatenation, or adjacent strings can pair them
// and change UTF-16 lengths.
const alone = value => {
  const last = value.charCodeAt(value.length - 1);
  return last >= 0xd800 && last < 0xdc00 ? value.slice(0, -1) + '\u{fffd}' : value;
};
// A change of a shadow tree that can add or remove a slot drops the slot map of its root.
let slotEpoch = 0;
const dropSlots = rec => {
  while (rec.up) rec = rec.up;
  const root = rec.host && rec.ref?.deref();
  if (root) root._slots = null;
};
const op = (code, a, b = 0, c = 0) => {
  if (size === codes.length) {
    const grown = new Int32Array(size * 2);
    grown.set(codes);
    codes = grown;
  }
  changed = stale = true;
  staleAt = geometry[2];
  version++;
  if (code === 2 || code === 3) {
    shape++;
    if (shadows) {
      const kid = records[b];
      if (kid.tag === 'slot' || kid.kids.length) {
        dropSlots(records[a]);
        if (code === 2 && kid.up) dropSlots(kid.up);
      }
    }
    if (readers) {
      const kid = records[b];
      if (code === 2 && kid.up) noteTree(kid, kid.up);
      noteTree(kid, records[a], code === 3);
    }
  }
  codes[size] = code;
  codes[size + 1] = a;
  codes[size + 2] = typeof b === 'string' ? (texts.push(alone(b)), b.length) : b;
  codes[size + 3] = typeof c === 'string' ? (texts.push(alone(c)), c.length) : c;
  size += 4;
  if (!scheduled) {
    scheduled = true;
    microtask(drain);
  } else if (size > 1 << 18) flush();
};
// Parsed `<webview>` records wait for a wrapper until the next layout. A wrapper registers its guest.
let parsedWebviews = null,
  pickFiles,
  openSelect;
const call = (name, ...args) => {
  flush();
  if (name === 'dom.html') {
    changed = true;
    shape++;
  }
  if (name === 'dom.scroll') {
    scrolled = true;
    scrollsRead = -1;
    scrolledAt = geometry[2];
    version++;
  } else if (
    name === 'dom.html' ||
    name === 'dom.focus' ||
    name === 'dom.target' ||
    name === 'dom.hover' ||
    name === 'dom.active' ||
    name === 'dom.font' ||
    name === 'dom.animation' ||
    name === 'dom.imageDensity' ||
    name === 'dom.sheet' ||
    name === 'dom.adopt' ||
    (name === 'dom.constructed' && args[0]) ||
    name === 'dom.popoverSource'
  ) {
    stale = true;
    staleAt = geometry[2];
    version++;
  }
  return host(name, ...args);
};
