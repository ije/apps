class Node {
  constructor(id, tag) {
    if (id === null) {
      this._m = new Record(null, tag, '');
      this.nodeType = 2;
      return;
    }
    const rec = (this._m = records[id]);
    this._id = id;
    this._nodes = this._elements = this._lists = this._held = null;
    this._parent = null;
    this._slot = 0;
    rec.ref = new WeakRef(this);
    wrapped.push(rec);
    registered.push(id);
    this.nodeType = types[tag] ?? 1;
    this.nodeName =
      names.get(tag) ??
      (tag[0] === '#' ? (tag === '#fragment' ? '#document-fragment' : tag) : tag.toUpperCase());
  }
  get ownerDocument() {
    if (this.nodeType === 9) return null;
    const root = this.getRootNode();
    return root.nodeType === 9 ? root : (root._owner ?? document);
  }
  get parentNode() {
    return of(this._m.up);
  }
  get parentElement() {
    const up = this._m.up;
    return up && up.tag[0] !== '#' ? of(up) : null;
  }
  get assignedSlot() {
    const slot = assignedSlot(this);
    return slot?.getRootNode().mode === 'closed' ? null : slot;
  }
  get childNodes() {
    return (this._nodes ??= liveList(this, 0) ?? listOf(NodeList, this._m.kids.map(of)));
  }
  get firstChild() {
    return of(this._m.kids[0]);
  }
  get lastChild() {
    const kids = this._m.kids;
    return of(kids[kids.length - 1]);
  }
  get nextSibling() {
    const rec = this._m;
    if (!rec.up) return null;
    const next = rec.up.kids[index(rec) + 1];
    if (next) next.i = rec.i + 1;
    return of(next);
  }
  get previousSibling() {
    const rec = this._m;
    if (!rec.up) return null;
    const previous = rec.up.kids[index(rec) - 1];
    if (previous) previous.i = rec.i - 1;
    return of(previous);
  }
  get isConnected() {
    let rec = this._m;
    while (rec.up ?? rec.host) rec = rec.up ?? rec.host;
    return rec.tag === '#document';
  }
  get textContent() {
    return text(this._m);
  }
  set textContent(value) {
    value = String(value ?? '');
    if (this instanceof CharacterData) {
      this.data = value;
      return;
    }
    // Like Chrome, keep a text child with the same text. The standard replaces it, so observers still see that.
    const kids = this._m.kids;
    if (
      value
        ? kids.length === 1 && kids[0].tag === '#text' && own(kids[0]) === value && !watched(this)
        : !kids.length && !own(this._m)
    )
      return;
    replaceAll(this, () => {
      release(this);
      detach(this._m);
      op(1, this._id, '');
      if (value) {
        const text = document.createTextNode(value);
        op(2, this._id, text._id, -1);
        text._m.up = this._m;
        text._m.i = 0;
        this._m.kids.push(text._m);
        hold(this, text);
        relist(this._m);
      }
    });
  }
  get nodeValue() {
    return this instanceof CharacterData ? this.textContent : null;
  }
  set nodeValue(value) {
    if (this instanceof CharacterData) this.textContent = value;
  }
  appendChild(child) {
    return this.insertBefore(child, null);
  }
  insertBefore(child, before) {
    if (!(child instanceof Node)) throw new TypeError('Expected a Node');
    before ??= null;
    if (child.nodeType === 11) {
      const rec = this._m,
        frag = child._m,
        ref = before?._m ?? null;
      if (this.nodeType !== 1 && this.nodeType !== 11 && this.nodeType !== 9)
        throw new DOMException('Invalid parent', 'HierarchyRequestError');
      if (ref && ref.up !== rec) throw new DOMException('Reference is not a child', 'NotFoundError');
      for (let up = rec; up; up = up.up ?? up.host)
        if (up === frag) throw new DOMException('Cannot create a DOM cycle', 'HierarchyRequestError');
      if (this.nodeType === 9) {
        const elements = frag.kids.filter(kid => kid.tag[0] !== '#').length;
        if (
          elements > 1 ||
          frag.kids.some(kid => kid.tag === '#text') ||
          (elements && rec.kids.some(kid => kid !== ref && kid.tag[0] !== '#'))
        )
          throw new DOMException('A document has one element and no text', 'HierarchyRequestError');
      }
      const kids = frag.kids,
        observed = observers.size > 0 && !quiet;
      if (!kids.length) return child;
      // Take all children out at once, as the standard does, so each move doesn't shift the rest. Ranges and
      // iterators need each removal.
      const drain = !anchors.size && !iterators.size && !frag.host;
      // Move unwrapped children as records to avoid retaining removed trees. Keep SVG wrapping: wrap infers
      // namespaces from parents.
      if (
        drain &&
        !observed &&
        !(this._nodes || this._elements || this._lists) &&
        !this._shadow &&
        !child._svg &&
        !this._svg &&
        !(this instanceof SVGElement) &&
        (this.nodeType === 1 || this.nodeType === 11 || this._id === 0) &&
        kids.some(kid => !kid.ref?.deref() && kid.tag !== 'link')
      ) {
        const connected = definitions.size > 0 && this.isConnected,
          root = shadows ? this.getRootNode() : null;
        frag.kids = [];
        for (const kid of kids) {
          kid.up = null;
          if (readers) noteTree(kid, frag);
        }
        relist(frag);
        // Insert each run before `ref` with one copy, not one splice per child.
        let run = [];
        const flush = () => {
          if (ref && run.length) {
            const at = index(ref),
              all = rec.kids;
            rec.kids = all.slice(0, at).concat(run, all.slice(at));
            run.forEach((kid, i) => {
              kid.i = at + i;
            });
            ref.i = at + run.length;
          }
          for (const kid of run) {
            if (connected) reactions(kid, 'connectedCallback');
            if (root) slotsIn(root, kid, true);
          }
          run = [];
        };
        for (const kid of kids) {
          if (kid.ref?.deref() || kid.tag === 'link') {
            flush();
            this.insertBefore(of(kid), before);
            continue;
          }
          op(2, this._id, kid.id, ref ? ref.id : -1);
          kid.up = rec;
          run.push(kid);
          if (!ref) kid.i = rec.kids.push(kid) - 1;
        }
        flush();
        if (requiredSelects) optionsChanged(rec);
        forgetRemoved();
        return child;
      }
      const nodes = kids.map(of);
      if (drain) {
        frag.kids = [];
        for (const kid of kids) {
          kid.up = null;
          if (readers) noteTree(kid, frag);
        }
        relist(frag);
      }
      quiet++;
      try {
        for (const node of nodes) this.insertBefore(node, before);
      } finally {
        quiet--;
      }
      if (observed) {
        change({ type: 'childList', target: child, removedNodes: listOf(NodeList, nodes) });
        change({
          type: 'childList',
          target: this,
          addedNodes: listOf(NodeList, nodes),
          previousSibling: nodes[0].previousSibling,
          nextSibling: before
        });
      }
      return child;
    }
    const rec = this._m,
      kid = child._m,
      ref = before?._m ?? null;
    if (
      child.nodeType === 9 ||
      child.nodeType === 2 ||
      (child.nodeType === 10 && this.nodeType !== 9) ||
      (this.nodeType !== 1 && this.nodeType !== 11 && this.nodeType !== 9)
    )
      throw new DOMException(
        child.nodeType === 9 || child.nodeType === 10 ? 'Invalid child' : 'Invalid parent',
        'HierarchyRequestError'
      );
    if (ref && ref.up !== rec) throw new DOMException('Reference is not a child', 'NotFoundError');
    for (let up = rec; up; up = up.up ?? up.host)
      if (up === kid) throw new DOMException('Cannot create a DOM cycle', 'HierarchyRequestError');
    if (
      this.nodeType === 9 &&
      (child.nodeType === 3 ||
        (child.nodeType === 1 &&
          rec.kids.some(other => other !== kid && other !== ref && other.tag[0] !== '#')))
    )
      throw new DOMException('A document has one element and no text', 'HierarchyRequestError');
    const observed = observers.size > 0 && !quiet,
      connected = definitions.size > 0 && child.isConnected,
      parented = !!kid.up;
    let removal = null;
    if (kid.up && (observed || shadows || anchors.size || iterators.size)) {
      const from = of(kid.up);
      if (observed)
        removal = {
          type: 'childList',
          target: from,
          removedNodes: listOf(NodeList, [child]),
          previousSibling: child.previousSibling,
          nextSibling: child.nextSibling
        };
      if (from._shadow) signal(from, child);
      rangesRemove(from, child, index(kid));
    }
    // Keep the option a select shows by default, so a new option inserted before it doesn't take its place.
    if (ref && (rec.tag === 'select' || (rec.tag === 'optgroup' && rec.up?.tag === 'select')))
      selectedness(rec.tag === 'select' ? this : of(rec.up));
    op(2, this._id, child._id, ref ? ref.id : -1);
    if (ref !== kid) {
      if (kid.up) {
        const from = kid.up.ref?.deref(),
          at = index(kid);
        cut(kid.up.kids, at);
        if (from && (from._nodes || from._elements || from._lists)) listRemove(from, kid, at);
      }
      kid.up = rec;
      if (ref) rec.kids.splice((kid.i = index(ref)), 0, kid);
      else kid.i = rec.kids.push(kid) - 1;
      if (this._nodes || this._elements || this._lists) listInsert(this, kid, kid.i);
    }
    hold(this, child);
    if (rec.tag === 'select' || rec.tag === 'optgroup')
      revalidate(rec.tag === 'select' ? this : this.parentElement);
    else if (requiredSelects) optionsChanged(rec);
    if (ref && anchors.size) {
      const at = index(kid);
      each(rec, range =>
        shift(
          range,
          rec,
          offset => offset > at,
          this,
          offset => offset + 1
        )
      );
    }
    if (connected && moving && child.isConnected) reactions(kid, 'connectedMoveCallback');
    else {
      if (connected) reactions(kid, 'disconnectedCallback');
      if (definitions.size && child.isConnected) reactions(kid, 'connectedCallback');
    }
    if (shadows) {
      if (this._shadow) signal(this, child);
      slotsIn(this.getRootNode(), kid, true);
    }
    if (parented) forgetRemoved();
    if (removal) change(removal);
    if (observed)
      change({
        type: 'childList',
        target: this,
        addedNodes: listOf(NodeList, [child]),
        previousSibling: child.previousSibling,
        nextSibling: child.nextSibling
      });
    if (this._m.tag === 'picture' && (kid.tag === 'img' || kid.tag === 'source'))
      for (const rec of this._m.kids) if (rec.tag === 'img') of(rec)._loadImage();
    if (kid.tag === 'link' && kid.attrs.has('href') && child.isConnected) {
      if (/(^|\s)(preload|modulepreload)(\s|$)/i.test(kid.attrs.get('rel') ?? ''))
        setTimeout(() => dispatch(child, new Event('error')));
      else child._loadSheet(true);
    }
    return child;
  }
  removeChild(child) {
    if (!(child instanceof Node) || child._m.up !== this._m)
      throw new DOMException('Node is not a child', 'NotFoundError');
    const observed = observers.size > 0 && !quiet,
      connected = definitions.size > 0 && child.isConnected,
      kid = child._m,
      i = index(kid);
    const record = observed
      ? {
          type: 'childList',
          target: this,
          removedNodes: listOf(NodeList, [child]),
          previousSibling: child.previousSibling,
          nextSibling: child.nextSibling
        }
      : null;
    if (this._shadow) signal(this, child);
    rangesRemove(this, child, i);
    op(3, this._id, child._id);
    cut(this._m.kids, i);
    kid.up = null;
    if (this._nodes || this._elements || this._lists) listRemove(this, kid, i);
    unhold(child);
    child._parent = null;
    if (this._m.tag === 'select' || this._m.tag === 'optgroup')
      revalidate(this._m.tag === 'select' ? this : this.parentElement);
    else if (requiredSelects) optionsChanged(this._m);
    if (connected) reactions(kid, 'disconnectedCallback');
    forgetRemoved(this, this._m.kids[i] ?? null);
    if (this._m.tag === 'picture' && (kid.tag === 'img' || kid.tag === 'source'))
      for (const image of kid.tag === 'img' ? [child] : this._m.kids.filter(rec => rec.tag === 'img').map(of))
        image._loadImage();
    if (record) change(record);
    return child;
  }
  replaceChild(child, old) {
    if (!(old instanceof Node) || old._m.up !== this._m)
      throw new DOMException('Node is not a child', 'NotFoundError');
    if (child === old) return old;
    const observed = observers.size > 0 && !quiet,
      previousSibling = observed ? old.previousSibling : null,
      nextSibling = observed ? (old.nextSibling === child ? child.nextSibling : old.nextSibling) : null,
      addedNodes = observed
        ? listOf(NodeList, child.nodeType === 11 ? child._m.kids.map(of) : [child])
        : null;
    quiet++;
    try {
      this.insertBefore(child, old);
      this.removeChild(old);
    } finally {
      quiet--;
    }
    if (observed)
      change({
        type: 'childList',
        target: this,
        addedNodes,
        removedNodes: listOf(NodeList, [old]),
        previousSibling,
        nextSibling
      });
    return old;
  }
  before(...children) {
    const parent = this.parentNode;
    if (!parent) return;
    const nodes = convert(children);
    let previous = this.previousSibling;
    while (previous && nodes.includes(previous)) previous = previous.previousSibling;
    const before = viable(previous ? previous.nextSibling : parent.firstChild, nodes);
    insertNodes(parent, nodes, before);
  }
  after(...children) {
    const parent = this.parentNode;
    if (!parent) return;
    const nodes = convert(children),
      before = viable(this.nextSibling, nodes);
    insertNodes(parent, nodes, before);
  }
  replaceWith(...children) {
    const parent = this.parentNode;
    if (!parent) return;
    const nodes = convert(children),
      before = viable(this.nextSibling, nodes);
    insertNodes(parent, nodes, before, this);
  }
  remove() {
    this.parentNode?.removeChild(this);
  }
  hasChildNodes() {
    return this._m.kids.length > 0;
  }
  contains(node) {
    for (let rec = node?._m; rec; rec = rec.up) if (rec === this._m) return true;
    return false;
  }
  getRootNode(options) {
    const composed = options?.composed;
    let rec = this._m;
    while (rec.up ?? (composed ? rec.host : null)) rec = rec.up ?? rec.host;
    return of(rec);
  }
  cloneNode(deep = false) {
    if (this.nodeType === 9) {
      const copy = this instanceof XMLDocument ? new XMLDocument(this._type) : wrap(create('#document'));
      copy._declaration = this._declaration;
      if (deep)
        for (const kid of this._m.kids.map(of))
          copy.append(
            kid.nodeType === 10
              ? document.implementation.createDocumentType(kid.name, kid.publicId, kid.systemId)
              : kid.cloneNode(true)
          );
      return copy;
    }
    const cloned =
      this.nodeType === 4
        ? document.createTextNode(this.data)
        : this.nodeType === 7
          ? new ProcessingInstruction(create('#comment', this.data), this.target)
          : this.nodeType === 3
            ? document.createTextNode(this.data)
            : this.nodeType === 8
              ? document.createComment(this.data)
              : this.nodeType === 11
                ? document.createDocumentFragment()
                : this.namespaceURI === XHTML
                  ? wrap(create(this.localName))
                  : document.createElementNS(this.namespaceURI, this._m.tag);
    if (this.nodeType === 1) {
      for (let i = 0, list = this._m.attrs.list; i < list.length; i += 2)
        cloned.setAttribute(list[i], list[i + 1]);
      if (this._value !== undefined) setValue(cloned, this._value);
      if (this._files) {
        cloned._files = fileList([...this._files]);
        showFiles(cloned);
      }
      if (this._checked !== undefined) {
        setChecked(cloned, this._checked);
        cloned._dirty = this._dirty;
      }
      if (this._selected !== undefined) cloned._selected = this._selected;
    }
    // Loop, not recursion: deep trees overflow the JavaScript stack. Fill each copy before it joins its parent.
    // Plain elements, texts and comments copy as records (op 10) and get wrappers only when read, so the namespace
    // that `wrap` infers must match. Other nodes clone through their wrappers. Templates clone their own content.
    // Entries: source record, its wrapper, copy record, copy wrapper, whether the copy is an SVG element.
    if (deep) {
      const nodes = [this._m, this, cloned._m, cloned, cloned instanceof SVGElement],
        starts = [],
        fast = !this._svg;
      for (let i = 0; i < nodes.length; i += 5) {
        starts.push(nodes.length);
        const rec = nodes[i],
          svg = nodes[i + 4];
        if (i && nodes[i + 1] instanceof HTMLTemplateElement) continue;
        for (const kid of rec.kids) {
          const tag = kid.tag,
            source = kid.ref?.deref(),
            inferred = tag === 'svg' || (svg && !integration.test(rec.tag));
          if (
            fast &&
            (tag === '#text' ||
              tag === '#comment' ||
              (tag[0] !== '#' &&
                !copied.test(tag) &&
                !definitions.has(tag) &&
                (!source || source.namespaceURI === (inferred ? SVG : XHTML))))
          ) {
            const copy = records[create(tag, tag[0] === '#' ? own(kid) : '', kid.id)];
            if (kid.attrs?.size) {
              copy.attrs = new Attrs(kid.attrs.list.slice());
              const id = copy.attrs.get('id');
              if (id) idAdd(id, copy);
            }
            nodes.push(kid, null, copy, null, inferred);
          } else {
            const child = source ?? of(kid),
              clone = child.cloneNode(child instanceof HTMLTemplateElement);
            nodes.push(kid, child, clone._m, clone, clone instanceof SVGElement);
          }
        }
      }
      // A wrapped copy under a record copy links as a record too. Its parent wraps after the whole copy is linked,
      // so `wrap` infers the namespace from the right ancestors, and then holds it.
      const held = [];
      for (let i = nodes.length - 5; i >= 0; i -= 5) {
        const parent = nodes[i + 2],
          start = starts[i / 5],
          end = starts[i / 5 + 1] ?? nodes.length;
        if (start === end) continue;
        for (let j = start; j < end; j += 5) {
          const kid = nodes[j + 2];
          if (nodes[i + 3] && (nodes[j + 3] || parent.tag === 'select' || parent.tag === 'optgroup'))
            nodes[i + 3].appendChild(nodes[j + 3] ?? of(kid));
          else {
            kid.up = parent;
            kid.i = parent.kids.push(kid) - 1;
            op(2, parent.id, kid.id, -1);
            if (nodes[j + 3]) held.push(parent, nodes[j + 3]);
          }
        }
        relist(parent);
      }
      for (let i = 0; i < held.length; i += 2) hold(of(held[i]), held[i + 1]);
    }
    const Type = this.nodeType === 1 && definitions.get(cloned.localName);
    if (Type) enqueue(cloned, Type);
    return cloned;
  }
  isSameNode(other) {
    return this === other;
  }
  lookupNamespaceURI(prefix) {
    if (prefix === 'xml') return 'http://www.w3.org/XML/1998/namespace';
    if (prefix === 'xmlns') return 'http://www.w3.org/2000/xmlns/';
    const node = this.nodeType === 9 ? this.documentElement : this.nodeType === 1 ? this : this.parentElement;
    for (let up = node; up; up = up.parentElement) {
      if ((up.prefix ?? null) === (prefix || null) && up.namespaceURI) return up.namespaceURI;
      const value = up._m.attrs.get(prefix ? 'xmlns:' + prefix : 'xmlns');
      if (value !== undefined) return value || null;
    }
    return null;
  }
  lookupPrefix(namespace) {
    if (!namespace) return null;
    for (
      let up = this.nodeType === 9 ? this.documentElement : this.nodeType === 1 ? this : this.parentElement;
      up;
      up = up.parentElement
    ) {
      if (up.namespaceURI === namespace && up.prefix) return up.prefix;
      for (const [key, value] of up._m.attrs)
        if (value === namespace && key.startsWith('xmlns:')) return key.slice(6);
    }
    return null;
  }
  isDefaultNamespace(namespace) {
    return this.lookupNamespaceURI(null) === (namespace || null);
  }
  isEqualNode(other) {
    if (!(other instanceof Node)) return false;
    for (const stack = [this._m, other._m]; stack.length;) {
      const b = stack.pop(),
        a = stack.pop();
      if (
        a.tag !== b.tag ||
        a.kids.length !== b.kids.length ||
        (a.attrs
          ? a.attrs.size !== b.attrs.size ||
            a.attrs.list.some((name, i) => !(i & 1) && b.attrs.get(name) !== a.attrs.list[i + 1])
          : own(a) !== own(b))
      )
        return false;
      for (let i = 0; i < a.kids.length; i++) stack.push(a.kids[i], b.kids[i]);
    }
    return true;
  }
  compareDocumentPosition(other) {
    if (this === other) return 0;
    const [a, b] = [this._m, other._m].map(rec => {
      const chain = [];
      for (; rec; rec = rec.up) chain.push(rec);
      return chain.reverse();
    });
    if (a[0] !== b[0]) return 1 | 32 | (a[0].id < b[0].id ? 4 : 2);
    let i = 0;
    while (a[i] && a[i] === b[i]) i++;
    if (i === a.length) return 4 | 16;
    if (i === b.length) return 2 | 8;
    return index(a[i]) < index(b[i]) ? 4 : 2;
  }
  normalize() {
    for (const child of this._m.kids.map(of)) {
      if (child.nodeType !== 3) {
        child.normalize();
        continue;
      }
      if (child.parentNode !== this) continue;
      if (!child.length) {
        child.remove();
        continue;
      }
      for (let next = child.nextSibling; next?.nodeType === 3; next = child.nextSibling) {
        const length = child.length,
          at = index(next._m);
        child.appendData(next.data);
        if (anchors.size) {
          each(next._m, range => shift(range, next._m, always, child, o => o + length));
          each(this._m, range =>
            shift(
              range,
              this._m,
              o => o === at,
              child,
              () => length
            )
          );
        }
        next.remove();
      }
    }
  }
  addEventListener(name, fn, options = false) {
    if (fn == null) return;
    if (typeof fn !== 'function' && typeof fn !== 'object') throw new TypeError('Invalid event listener');
    const abortSignal = options?.signal;
    if (abortSignal !== undefined && !(abortSignal instanceof AbortSignal)) throw new TypeError('Invalid abort signal');
    if (abortSignal?.aborted) return;
    name = String(name);
    const capture = typeof options === 'boolean' ? options : !!options?.capture;
    let listeners = events.get(this);
    if (!listeners) events.set(this, (listeners = new Map()));
    const list = listeners.get(name) ?? [];
    if (list.some(item => item.fn === fn && item.capture === capture)) return;
    const scroll = name === 'wheel' || name === 'mousewheel' || name === 'touchstart' || name === 'touchmove';
    if (name === 'wheel' && !wheeling) {
      wheeling = true;
      call('dom.wheel');
    }
    if (name === 'animationiteration' && !iterating) {
      iterating = true;
      call('dom.iterations');
    }
    const item = {
      fn,
      capture,
      once: !!options?.once,
      passive: !!(
        options?.passive ??
        (scroll &&
          (this === globalThis ||
            this === document ||
            this === document.documentElement ||
            this === document.body))
      ),
      signal: abortSignal,
      abort: null
    };
    list.push(item);
    listeners.set(name, list);
    item.signal?.addEventListener(
      'abort',
      (item.abort = () => {
        const now = listeners.get(name);
        if (now.includes(item))
          listeners.set(
            name,
            now.filter(other => other !== item)
          );
      }),
      { once: true }
    );
  }
  removeEventListener(name, fn, options = false) {
    name = String(name);
    const capture = typeof options === 'boolean' ? options : !!options?.capture,
      listeners = events.get(this),
      list = listeners?.get(name),
      item = list?.find(item => item.fn === fn && item.capture === capture);
    if (!item) return;
    item.signal?.removeEventListener('abort', item.abort);
    listeners.set(
      name,
      list.filter(other => other !== item)
    );
  }
  dispatchEvent(event) {
    if (!(event instanceof Event)) throw new TypeError('Expected an Event');
    const state = eventState(event);
    if (!state.dispatching) state.trusted = false;
    return event.type === 'click' && event instanceof MouseEvent
      ? activateClick(this, event)
      : dispatch(this, event);
  }
}
Object.setPrototypeOf(Node.prototype, EventTarget.prototype);
Object.setPrototypeOf(Node, EventTarget);
for (const [name, value] of Object.entries({
  ELEMENT_NODE: 1,
  ATTRIBUTE_NODE: 2,
  TEXT_NODE: 3,
  CDATA_SECTION_NODE: 4,
  PROCESSING_INSTRUCTION_NODE: 7,
  COMMENT_NODE: 8,
  DOCUMENT_NODE: 9,
  DOCUMENT_TYPE_NODE: 10,
  DOCUMENT_FRAGMENT_NODE: 11,
  DOCUMENT_POSITION_DISCONNECTED: 1,
  DOCUMENT_POSITION_PRECEDING: 2,
  DOCUMENT_POSITION_FOLLOWING: 4,
  DOCUMENT_POSITION_CONTAINS: 8,
  DOCUMENT_POSITION_CONTAINED_BY: 16,
  DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32
})) {
  Node[name] = value;
  Node.prototype[name] = value;
}
class Attr extends Node {
  constructor(ownerElement, name, value) {
    super(null, '#attr');
    this.ownerElement = ownerElement;
    this.name = this.nodeName = name;
    this.localName = ownerElement && ownerElement.namespaceURI !== XHTML ? name.replace(/^.*:/, '') : name;
    this.prefix = this.localName === name ? null : name.slice(0, -this.localName.length - 1);
    this.namespaceURI =
      ownerElement?._spaces?.get(name) ?? (this.prefix ? ownerElement.lookupNamespaceURI(this.prefix) : null);
    this.specified = true;
    this._value = value;
  }
  get value() {
    return this.ownerElement?._m.attrs.get(this.name) ?? this._value;
  }
  set value(value) {
    this._value = String(value);
    this.ownerElement?.setAttribute(this.name, this._value);
  }
  get nodeValue() {
    return this.value;
  }
  set nodeValue(value) {
    this.value = value ?? '';
  }
  get textContent() {
    return this.value;
  }
  set textContent(value) {
    this.value = value ?? '';
  }
  get ownerDocument() {
    return this.ownerElement?.ownerDocument ?? document;
  }
  getRootNode() {
    return this;
  }
  cloneNode() {
    return new Attr(null, this.name, this.value);
  }
  isEqualNode(other) {
    return other instanceof Attr && other.name === this.name && other.value === this.value;
  }
}
class CharacterData extends Node {
  get data() {
    return own(this._m);
  }
  set data(value) {
    this.replaceData(0, this.length, String(value ?? ''));
  }
  get length() {
    return this.data.length;
  }
  substringData(offset, count) {
    offset >>>= 0;
    const value = this.data;
    if (offset > value.length) throw new DOMException('Invalid offset', 'IndexSizeError');
    return value.slice(offset, offset + (count >>> 0));
  }
  appendData(data) {
    this.replaceData(this.length, 0, data);
  }
  deleteData(offset, count) {
    this.replaceData(offset, count, '');
  }
  insertData(offset, data) {
    this.replaceData(offset, 0, data);
  }
  replaceData(offset, count, data) {
    const rec = this._m,
      value = own(rec);
    offset >>>= 0;
    data = String(data);
    if (offset > value.length) throw new DOMException('Invalid offset', 'IndexSizeError');
    count = Math.min(count >>> 0, value.length - offset);
    const next = value.slice(0, offset) + data + value.slice(offset + count);
    if (next !== value) {
      rec.text = next;
      if (looseRanges) shape++;
      op(1, this._id, next);
      if (requiredSelects && this.nodeType === 3) optionsChanged(rec.up);
    }
    if (anchors.size)
      each(
        rec,
        range =>
          shift(
            range,
            rec,
            at => at > offset && at <= offset + count,
            this,
            () => offset
          ) |
          shift(
            range,
            rec,
            at => at > offset + count,
            this,
            at => at + data.length - count
          )
      );
    if (observers.size) change({ type: 'characterData', target: this, oldValue: value });
  }
}
class Text extends CharacterData {
  constructor(data = '', tag) {
    super(tag ? data : create('#text', String(data)), '#text');
  }
  splitText(offset) {
    offset >>>= 0;
    const value = this.data;
    if (offset > value.length) throw new DOMException('Invalid offset', 'IndexSizeError');
    const other = document.createTextNode(value.slice(offset)),
      parent = this.parentNode;
    if (parent) {
      parent.insertBefore(other, this.nextSibling);
      const at = index(this._m);
      if (anchors.size) {
        each(this._m, range =>
          shift(
            range,
            this._m,
            o => o > offset,
            other,
            o => o - offset
          )
        );
        each(parent._m, range =>
          shift(
            range,
            parent._m,
            o => o === at + 1,
            parent,
            o => o + 1
          )
        );
      }
    }
    this.replaceData(offset, value.length - offset, '');
    return other;
  }
  get wholeText() {
    let node = this,
      text = '';
    while (node.previousSibling?.nodeType === 3) node = node.previousSibling;
    for (; node?.nodeType === 3; node = node.nextSibling) text += node.data;
    return text;
  }
}
// XML documents hold these as text and comments with another wrapper, which the tree keeps.
class CDATASection extends Text {
  constructor(id) {
    super(id, '#text');
    this.nodeType = 4;
    this.nodeName = '#cdata-section';
  }
}
class Comment extends CharacterData {
  constructor(data = '', tag) {
    super(tag ? data : create('#comment', String(data)), '#comment');
  }
}
class ProcessingInstruction extends CharacterData {
  constructor(id, target) {
    super(id, '#comment');
    this.nodeType = 7;
    this.nodeName = this.target = target;
  }
}
class DocumentType extends Node {
  constructor(id, tag) {
    super(id, tag);
    this.nodeName = this.name;
  }
  get name() {
    return own(this._m).split('\0')[0];
  }
  get publicId() {
    return own(this._m).split('\0')[1] ?? '';
  }
  get systemId() {
    return own(this._m).split('\0')[2] ?? '';
  }
  get textContent() {
    return null;
  }
  set textContent(_) {}
  get nodeValue() {
    return null;
  }
  set nodeValue(_) {}
}
const quirks = doctype =>
  !doctype ||
  doctype.name !== 'html' ||
  /^(-\/\/w3o\/\/dtd w3 html strict 3\.0\/\/en\/\/|-\/w3c\/dtd html 4\.0 transitional\/en|html)$/i.test(
    doctype.publicId
  ) ||
  doctype.systemId.toLowerCase() === 'http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd' ||
  /^(\+\/\/silmaril\/\/dtd html pro v0r11 19970101\/\/|-\/\/(as|advasoft ltd)\/\/dtd html 3\.0 aswedit \+ extensions\/\/|-\/\/ietf\/\/dtd html|-\/\/metrius\/\/dtd metrius presentational\/\/|-\/\/microsoft\/\/dtd internet explorer [23]\.0|-\/\/netscape comm\. corp\.\/\/dtd|-\/\/o'reilly and associates\/\/dtd html|-\/\/softquad|-\/\/spyglass\/\/dtd html 2\.0 extended\/\/|-\/\/sq\/\/dtd html 2\.0 hotmetal \+ extensions\/\/|-\/\/sun microsystems corp\.\/\/dtd hotjava|-\/\/w3c\/\/dtd html (3|4\.0 (frameset|transitional)|experimental)|-\/\/w3c\/\/dtd w3 html\/\/|-\/\/w3o\/\/dtd w3 html 3\.0\/\/|-\/\/webtechs\/\/dtd mozilla html)/i.test(
    doctype.publicId
  ) ||
  (!doctype.systemId && /^-\/\/w3c\/\/dtd html 4\.01 (frameset|transitional)\/\//i.test(doctype.publicId));
