class List extends Array {
  static get [Symbol.species]() {
    return Array;
  }
  item(index) {
    return this[index] ?? null;
  }
  toString() {
    return Object.prototype.toString.call(this);
  }
}
class NodeList extends List {}
// Lists give these to the runtime's own code, as a property of the page can hide a method.
const raw = Symbol(),
  lookup = Symbol(),
  owner = Symbol();
class HTMLCollection extends List {
  namedItem(name) {
    if (name === '') return null;
    for (const element of this[raw] ?? this)
      if (
        element._m.attrs.get('id') === name ||
        (element.namespaceURI === XHTML && element._m.attrs.get('name') === name)
      )
        return element;
    return null;
  }
}
// Other live lists are proxies that look for their nodes again after a change of what they read: elements with some
// tags or classes below a root, and some attributes. Only lists that are up to date wait for changes, by what they
// read and by their root, or under null without one.
let readers = 0,
  readersLimit = 1024,
  nameShape = 0;
const tagReaders = new Map(),
  classReaders = new Map(),
  attrReaders = new Map(),
  readAttrs = /^(id|name|type|form|for|href)$/;
// Lists of elements by tag or class only lose `gone`, an element that leaves the tree.
const wakeSet = (roots, root, gone) => {
  const set = roots.get(root);
  if (!set) return;
  readers -= set.size;
  for (const ref of set) {
    const reader = ref.deref();
    if (reader && gone && reader.reads.drops && !reader.stale) {
      reader.drop(gone);
      continue;
    }
    if (reader) reader.stale = true;
    set.delete(ref);
  }
  if (set.size) readers += set.size;
  else roots.delete(root);
};
const wake = (roots, at, gone) => {
  if (!roots?.size) return;
  wakeSet(roots, null, gone);
  for (let rec = at; rec && roots.size; rec = rec.up) wakeSet(roots, rec, gone);
};
const wakeAll = () => {
  for (const map of [tagReaders, classReaders])
    for (const roots of map.values()) for (const root of [...roots.keys()]) wakeSet(roots, root);
};
const noteClasses = (rec, old, value) => {
  const before = old ? old.split(/[\t\n\f\r ]+/) : [],
    after = value ? value.split(/[\t\n\f\r ]+/) : [];
  for (const name of before)
    if (classReaders.has(name) && !after.includes(name)) wake(classReaders.get(name), rec);
  for (const name of after)
    if (classReaders.has(name) && !before.includes(name)) wake(classReaders.get(name), rec);
};
const noteNode = (rec, parent, leaves) => {
  const gone = leaves ? rec : null;
  if (!parent || rec.tag[0] === '#') return;
  wake(tagReaders.get(rec.tag), parent, gone);
  wake(tagReaders.get('*'), parent, gone);
  if (rec.tag.includes('-')) wake(tagReaders.get('-'), parent);
  if (classReaders.size) {
    const value = rec.attrs.get('class');
    if (value) for (const name of value.split(/[\t\n\f\r ]+/)) wake(classReaders.get(name), parent, gone);
  }
};
// A node that joins or leaves `parent`. A big subtree counts as a change of everything.
const noteTree = (kid, parent, leaves = false) => {
  if (!kid.kids.length) return noteNode(kid, parent, leaves);
  const stack = [kid];
  for (let count = 0; stack.length; count++) {
    if (count === 64) return wakeAll();
    const rec = stack.pop();
    noteNode(rec, parent, leaves);
    for (const kid of rec.kids) stack.push(kid);
  }
};
const reserved = new Map();
class Live {
  constructor(read, reads, named) {
    this.read = read;
    this.reads = reads;
    this.version = 0;
    this.ref = this.list = null;
    this.named = named;
    this.stale = true;
    this.names = null;
    this.namesAt = 0;
  }
  drop(rec) {
    const list = this.list,
      last = list.length - 1;
    if (last < 0) return;
    const at =
      list[0]._m === rec ? 0 : list[last]._m === rec ? last : list.findIndex(node => node._m === rec);
    if (at >= 0) {
      if (at === last) list.length = last;
      else list.splice(at, 1);
      this.names = null;
    }
  }
  sync(list) {
    if (this.reads ? this.stale : this.version !== version || this.stale) {
      if (!this.reads) this.version = version;
      this.stale = false;
      this.names = null;
      this.list = list;
      if (this.reads) waitFor(this, this.reads);
      const found = this.read();
      list.length = found.length;
      for (let i = 0; i < found.length; i++) if (list[i] !== found[i]) list[i] = found[i];
    }
    return list;
  }
  // The elements by `id` and `name`. Like the properties of the browser's lists, they hide nothing but array methods.
  byName(list, key, hidden = false) {
    const code = typeof key === 'string' && this.named ? key.charCodeAt(0) : 48;
    if (code >= 48 && code <= 57) return undefined;
    if (!hidden) {
      let own = reserved.get(Object.getPrototypeOf(list));
      if (!own) {
        own = new Set(Object.getOwnPropertyNames(Object.prototype).concat('length'));
        for (
          let type = Object.getPrototypeOf(list);
          type !== Array.prototype;
          type = Object.getPrototypeOf(type)
        )
          for (const name of Object.getOwnPropertyNames(type)) own.add(name);
        reserved.set(Object.getPrototypeOf(list), own);
      }
      if (own.has(key)) return undefined;
    }
    if (!this.names || this.namesAt !== nameShape) {
      this.names = new Map();
      this.namesAt = nameShape;
      for (const node of list)
        for (const name of new Set([
          node._m.attrs.get('id'),
          node.namespaceURI === XHTML ? node._m.attrs.get('name') : ''
        ]))
          if (name) {
            const found = this.names.get(name);
            if (found) found.push(node);
            else this.names.set(name, [node]);
          }
    }
    const found = this.names.get(key);
    return found && (found.length > 1 ? this.named(key, found) : found[0]);
  }
  get(list, key) {
    if (!this.reads || this.stale) this.sync(list);
    if (typeof key === 'string') {
      const code = key.charCodeAt(0);
      if ((code >= 48 && code <= 57) || key === 'length') return list[key];
      return this.byName(list, key) ?? list[key];
    }
    if (key === raw) return list;
    if (key === lookup) return name => this.byName(list, name, true);
    return list[key];
  }
  has(list, key) {
    this.sync(list);
    return key in list || this.byName(list, key) !== undefined;
  }
  set(list, key, value) {
    list[key] = value;
    return true;
  }
  ownKeys(list) {
    this.byName(this.sync(list), 'x');
    return [
      ...new Set(
        Reflect.ownKeys(list)
          .filter(key => key !== owner)
          .concat(this.names ? [...this.names.keys()].filter(key => this.byName(list, key)) : [])
      )
    ];
  }
  getOwnPropertyDescriptor(list, key) {
    this.sync(list);
    const own = Reflect.getOwnPropertyDescriptor(list, key);
    if (own) return own;
    const value = this.byName(list, key);
    return value && { value, configurable: true, enumerable: false, writable: false };
  }
}
const collections = new WeakMap(),
  first = (_, found) => found[0];
const waitFor = (reader, { root = null, tags = [], classes = [], attrs = [] }) => {
  const ref = (reader.ref ??= new WeakRef(reader));
  for (const [map, keys] of [
    [tagReaders, tags],
    [classReaders, classes],
    [attrReaders, attrs]
  ])
    for (const key of keys) {
      let roots = map.get(key);
      if (!roots) map.set(key, (roots = new Map()));
      let set = roots.get(root);
      if (!set) roots.set(root, (set = new Set()));
      readers -= set.size;
      set.add(ref);
      readers += set.size;
    }
  if (readers <= readersLimit) return;
  readers = 0;
  for (const map of [tagReaders, classReaders, attrReaders])
    for (const [key, roots] of map) {
      for (const [root, set] of roots) {
        for (const ref of set) if (!ref.deref()) set.delete(ref);
        readers += set.size;
        if (!set.size) roots.delete(root);
      }
      if (!roots.size) map.delete(key);
    }
  readersLimit = Math.max(1024, readers * 2);
};
// The live list `key` of a node, the same one while the page holds it. It reads everything without `reads`.
const live = (node, key, Type, read, reads, named = first, handler = Live) => {
  let lists = collections.get(node);
  if (!lists) collections.set(node, (lists = new Map()));
  let list = lists.get(key)?.deref();
  if (!list) {
    if (lists.size >= (lists.limit ?? 32)) {
      for (const [key, ref] of lists) if (!ref.deref()) lists.delete(key);
      lists.limit = Math.max(32, lists.size * 2);
    }
    const items = listOf(Type, []),
      reader = new handler(read, reads, named);
    items[owner] = node;
    list = new Proxy(items, reader);
    lists.set(key, new WeakRef(list));
  }
  return list;
};
const all = (root, test) => {
  const found = [];
  find(root, rec => {
    if (rec.tag[0] !== '#' && test(rec)) found.push(of(rec));
    return false;
  });
  return found;
};
class NamedNodeMap extends List {
  getNamedItem(name) {
    return this.find(attr => attr.name === name) ?? null;
  }
}
class DOMRectList extends List {}
const badAttr = name => {
  if (!name || /[\0\t\n\f\r />=]/.test(name))
    throw new DOMException(`'${name}' is not a valid attribute name`, 'InvalidCharacterError');
  return name;
};
const attrNode = (element, name) => {
  const nodes = (element._attrs ??= new Map());
  let attr = nodes.get(name);
  if (attr?.ownerElement !== element)
    nodes.set(name, (attr = new Attr(element, name, element._m.attrs.get(name))));
  return attr;
};
const token = value => {
  value = String(value);
  if (!value) throw new DOMException('Token is empty', 'SyntaxError');
  if (/[\t\n\f\r ]/.test(value)) throw new DOMException('Token contains whitespace', 'InvalidCharacterError');
  return value;
};
const tokens = list => {
  const value = list.value;
  if (value !== list._source) {
    list._source = value;
    list._tokens = [...new Set(value.split(/[\t\n\f\r ]+/).filter(Boolean))];
  }
  return list._tokens;
};
// Keep the parsed tokens of an own write, so the next read does not split the value again.
const setTokens = (list, next) => {
  const value = next.join(' ');
  list.value = value;
  list._source = value;
  list._tokens = next;
};
const tokenIndex = key => {
  if (typeof key !== 'string') return -1;
  const i = +key;
  return i >>> 0 === i && String(i) === key ? i : -1;
};
const indexed = {
  get(list, key, receiver) {
    const i = tokenIndex(key);
    return i < 0 ? Reflect.get(list, key, receiver) : tokens(list)[i];
  },
  has(list, key) {
    const i = tokenIndex(key);
    return i < 0 ? Reflect.has(list, key) : i < tokens(list).length;
  }
};
// Resolve the list once per method to avoid repeated proxy traps.
const rawLists = new WeakMap(),
  rawList = list => rawLists.get(list) ?? list;
class DOMTokenList {
  constructor(element, name) {
    this._element = element;
    this._name = name;
    this._source = null;
    this._tokens = null;
    const proxy = new Proxy(this, indexed);
    rawLists.set(proxy, this);
    return proxy;
  }
  get value() {
    const list = rawList(this);
    return list._element.getAttribute(list._name) ?? '';
  }
  set value(value) {
    const list = rawList(this);
    list._element.setAttribute(list._name, value);
  }
  get length() {
    return tokens(rawList(this)).length;
  }
  item(index) {
    return tokens(rawList(this))[index] ?? null;
  }
  contains(value) {
    return tokens(rawList(this)).includes(String(value));
  }
  add(...values) {
    const list = rawList(this),
      next = tokens(list).slice();
    for (const value of values.map(token)) if (!next.includes(value)) next.push(value);
    if (next.length || list._element.hasAttribute(list._name)) setTokens(list, next);
  }
  remove(...values) {
    const list = rawList(this);
    values = values.map(token);
    const next = tokens(list).filter(value => !values.includes(value));
    if (next.length || list._element.hasAttribute(list._name)) setTokens(list, next);
  }
  toggle(value, force) {
    const list = rawList(this);
    value = token(value);
    const add = force === undefined ? !list.contains(value) : !!force;
    if (add) list.add(value);
    else list.remove(value);
    return add;
  }
  replace(old, value) {
    const list = rawList(this);
    old = token(old);
    value = token(value);
    const next = tokens(list).slice(),
      index = next.indexOf(old);
    if (index < 0) return false;
    next[index] = value;
    setTokens(list, [...new Set(next)]);
    return true;
  }
  supports() {
    if (rawList(this)._name !== 'rel') throw new TypeError('DOMTokenList has no supported tokens');
    return true;
  }
  forEach(fn, thisArg) {
    tokens(rawList(this)).forEach((value, index) => fn.call(thisArg, value, index, this));
  }
  keys() {
    return tokens(rawList(this)).keys();
  }
  values() {
    return tokens(rawList(this)).values();
  }
  entries() {
    return tokens(rawList(this)).entries();
  }
  [Symbol.iterator]() {
    return this.values();
  }
  toString() {
    return rawList(this).value;
  }
}
