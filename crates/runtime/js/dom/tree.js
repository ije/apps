const xmlName = /^[A-Za-z_:\u0080-\uffff][\w:.\u0080-\uffff-]*$/;
const create = (tag, text = '', from = -1) => {
  if (!names.has(tag)) {
    if (!xmlName.test(tag) && !types[tag]) throw new DOMException('Invalid tag', 'InvalidCharacterError');
    names.set(tag, tag[0] === '#' ? (tag === '#fragment' ? '#document-fragment' : tag) : tag.toUpperCase());
  }
  if (!pool.length) pool = host('dom.reserve', (reserve = Math.min(reserve * 2, 1024))).reverse();
  const id = pool.pop();
  records[id] = new Record(id, tag, text);
  if (tag.includes('-')) customTags.add(tag);
  if (from < 0) op(0, id, tag, text);
  else op(10, id, from);
  if (tag === 'base' || tag === 'title') rare[tag]++;
  return id;
};
let declarative = null;
// Attach the declarative shadow roots of the last `load`. Only the page parser and `setHTMLUnsafe()` do this.
const attachDeclarative = () => {
  const list = declarative;
  declarative = null;
  for (const rec of list ?? []) {
    const template = of(rec),
      host = template.parentNode,
      mode = rec.attrs.get('shadowrootmode').toLowerCase();
    if (host?.nodeType !== 1 || host._shadow || (mode !== 'open' && mode !== 'closed')) continue;
    try {
      host
        .attachShadow({
          mode,
          delegatesFocus: rec.attrs.has('shadowrootdelegatesfocus'),
          clonable: rec.attrs.has('shadowrootclonable'),
          serializable: rec.attrs.has('shadowrootserializable')
        })
        .append(template.content);
      template.remove();
    } catch {}
  }
};
// The session that a `<terminal>` element shows, and the element that shows a session. `terminalOf` gives
// the ID of the session, or nothing without a session that is open.
const terminalSession = globalThis.__appsTerminal,
  terminalSessions = new WeakMap(),
  terminalViews = new WeakMap();
delete globalThis.__appsTerminal;
const terminalOf = node => terminalSession?.(terminalSessions.get(node));
const load = list => {
  version++;
  shape++;
  declarative = null;
  let media = false,
    radios = null,
    controls = null;
  for (let i = 0; i < list.length;) {
    const rec = (records[list[i]] = new Record(list[i], list[i + 2], list[i + 3])),
      up = records[list[i + 1]],
      end = i + 5 + 2 * list[i + 4];
    if (end > i + 5) {
      rec.attrs = new Attrs(list.slice(i + 5, end));
      const id = rec.attrs.get('id');
      if (id) idAdd(id, rec);
    }
    const tag = rec.tag;
    if (tag.includes('-')) customTags.add(tag);
    if (tag === 'base' || tag === 'title') rare[tag]++;
    if (tag === 'template' && end > i + 5 && rec.attrs.has('shadowrootmode')) (declarative ??= []).push(rec);
    media ||= tag === 'img' || tag === 'video' || tag === 'audio' || tag === 'link';
    if (tag === 'webview') (parsedWebviews ??= []).push(rec);
    if (readers) noteNode(rec, up);
    if (tag === 'input' && end > i + 5 && rec.attrs.has('checked')) (radios ??= []).push(rec);
    if ((tag === 'input' || tag === 'select' || tag === 'textarea') && end > i + 5 && limited(rec.attrs))
      (controls ??= []).push(rec);
    i = end;
    if (up) {
      rec.up = up;
      rec.i = up.kids.push(rec) - 1;
    }
  }
  if (radios)
    for (const rec of radios) {
      const node = of(rec);
      if (node.type === 'radio') setChecked(node, true);
    }
  if (controls) for (const rec of controls) revalidate(of(rec));
  return media;
};
const of = rec => (rec ? (rec.ref?.deref() ?? wrap(rec.id)) : null);
// A cached list holds the wrappers of its nodes, so drop it whenever the children change, or it keeps removed
// nodes alive.
// `childNodes` and `children` are live, but plain arrays, so that reads are fast: each change of the children
// also changes the lists that the page has read. After a change a node holds its lists weakly until the next
// read, so lists that the page dropped go away.
const listRef = Symbol();
const liveList = (node, i) => {
  const key = i ? '_elements' : '_nodes',
    list = node[key];
  if (!list) return node._lists?.[i]?.deref() ?? null;
  node[key] = null;
  (node._lists ??= [null, null])[i] = list[listRef] ??= new WeakRef(list);
  return list;
};
// JavaScriptCore shifts the front of an array in constant time, where a splice moves all its items.
const cut = (list, at) => (at === 0 ? list.shift() : list.splice(at, 1));
// The place of an item near index `near` of a list that is `size` long, searched from the nearer end.
const seek = (list, item, near, size) => (near * 2 < size ? list.indexOf(item) : list.lastIndexOf(item));
// The page can write to these arrays. A list that is not as expected around the change is made again.
const listInsert = (node, kid, at) => {
  const nodes = liveList(node, 0),
    elements = kid.tag[0] === '#' ? null : liveList(node, 1),
    kids = node._m.kids;
  let next = at + 1;
  if (elements) while (next < kids.length && kids[next].tag[0] === '#') next++;
  const i = elements && next < kids.length ? seek(elements, of(kids[next]), next, kids.length) : 0;
  if (
    (nodes && (nodes.length !== kids.length - 1 || (at < nodes.length && nodes[at] !== of(kids[at + 1])))) ||
    i < 0
  )
    return relist(node._m);
  if (nodes)
    if (at === nodes.length) nodes.push(of(kid));
    else nodes.splice(at, 0, of(kid));
  if (elements)
    if (next === kids.length) elements.push(of(kid));
    else elements.splice(i, 0, of(kid));
};
const listRemove = (node, kid, at) => {
  const nodes = liveList(node, 0),
    elements = kid.tag[0] === '#' ? null : liveList(node, 1),
    i = elements ? seek(elements, of(kid), at, node._m.kids.length + 1) : 0;
  if ((nodes && (nodes.length !== node._m.kids.length + 1 || nodes[at] !== of(kid))) || i < 0)
    return relist(node._m);
  if (nodes) cut(nodes, at);
  if (elements) cut(elements, i);
};
const relist = rec => {
  const node = rec.ref?.deref();
  if (!node || !(node._nodes || node._elements || node._lists)) return;
  const nodes = liveList(node, 0),
    elements = liveList(node, 1);
  if (nodes) {
    nodes.length = 0;
    for (const kid of rec.kids) nodes.push(of(kid));
  }
  if (elements) {
    elements.length = 0;
    for (const kid of rec.kids) if (kid.tag[0] !== '#') elements.push(of(kid));
  }
  if (!nodes && !elements) node._lists = null;
};
const ids = new Map();
const idAdd = (id, rec) => {
  const at = ids.get(id);
  if (!at) ids.set(id, rec);
  else if (Array.isArray(at)) {
    if (!at.includes(rec)) at.push(rec);
  } else if (at !== rec) ids.set(id, [at, rec]);
};
const idDrop = (id, rec) => {
  const at = ids.get(id);
  if (at === rec) ids.delete(id);
  else if (Array.isArray(at)) {
    const i = at.indexOf(rec);
    if (i >= 0) at.splice(i, 1);
    if (at.length === 1) ids.set(id, at[0]);
  }
};
// The elements with this id inside `root`, in no order.
const idsWithin = (root, id) => {
  const at = id && ids.get(id);
  if (!at) return [];
  const inside = rec => {
    if (records[rec.id] !== rec || rec.attrs?.get('id') !== id) return false;
    for (let up = rec.up; up; up = up.up) {
      if (up === root) return true;
      if (up.tag === 'template') return false;
    }
    return false;
  };
  return Array.isArray(at) ? at.filter(inside) : inside(at) ? [at] : [];
};
const idSelector = /^#(?:--|-?[A-Za-z_\u0080-\uffff])[\w\u0080-\uffff-]*$/;
const index = rec => {
  const kids = rec.up.kids;
  let i = rec.i;
  if (kids[i] !== rec)
    rec.i = i = kids[i + 1] === rec ? i + 1 : kids[i - 1] === rec ? i - 1 : kids.indexOf(rec);
  return i;
};
const own = rec => (rec.text ??= host('dom.source', rec.id));
const text = root => {
  let value = '';
  const stack = [root];
  while (stack.length) {
    const rec = stack.pop();
    if (rec !== root && (rec.tag === '#comment' || rec.tag === '#doctype')) continue;
    value += own(rec);
    for (let i = rec.kids.length; i--;) stack.push(rec.kids[i]);
  }
  return value;
};
const find = (root, test) => {
  const stack = [];
  for (let i = root.kids.length; i--;) stack.push(root.kids[i]);
  while (stack.length) {
    const rec = stack.pop();
    if (test(rec)) return of(rec);
    if (rec.tag !== 'template') for (let i = rec.kids.length; i--;) stack.push(rec.kids[i]);
  }
  return null;
};
const detach = rec => {
  version++;
  shape++;
  if (rec.kids.length) {
    if (shadows) dropSlots(rec);
    if (readers) for (const kid of rec.kids) noteTree(kid, rec);
    for (const kid of rec.kids) kid.up = null;
    rec.kids = [];
    detached = true;
    relist(rec);
  }
  rec.text = '';
};
const unhold = child => {
  const parent = child._parent;
  if (!parent) return;
  const last = parent._held.pop();
  if (last !== child) {
    parent._held[child._slot] = last;
    last._slot = child._slot;
  }
};
const hold = (parent, child) => {
  unhold(child);
  child._parent = parent;
  child._slot = (parent._held ??= []).push(child) - 1;
};
const release = node => {
  if (node._held) for (const child of node._held) child._parent = null;
  node._held = null;
};
