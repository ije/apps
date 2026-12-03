class Document extends Node {
  constructor(id, tag) {
    super(tag ? id : create('#document'), '#document');
  }
  get textContent() {
    return null;
  }
  set textContent(_) {}
  _target(element) {
    call('dom.target', element?._id ?? null);
  }
  // As in browsers, a fragment shows its target: each `hidden=until-found` box around it gets `beforematch` and loses `hidden`, and closed details open.
  _reveal(element) {
    for (let node = element; node; node = node.parentElement) {
      if (node.getAttribute('hidden')?.toLowerCase() === 'until-found') {
        node.dispatchEvent(new Event('beforematch', { bubbles: true }));
        node.removeAttribute('hidden');
      } else if (
        node.localName === 'details' &&
        !node.open &&
        node !== element &&
        !node.querySelector(':scope > summary')?.contains(element)
      )
        node.open = true;
    }
  }
  createElement(tag) {
    if (this instanceof XMLDocument)
      return this._element(
        create(String(tag)),
        this.contentType === 'application/xhtml+xml' ? XHTML : null,
        String(tag)
      );
    tag = String(tag).toLowerCase();
    if (tag[0] === '#') throw new DOMException('Invalid tag', 'InvalidCharacterError');
    const Type = definitions.get(tag);
    if (Type) {
      constructing = { tag };
      try {
        return new Type();
      } finally {
        constructing = null;
      }
    }
    return this === document ? wrap(create(tag)) : owned(this, wrap(create(tag)));
  }
  createAttribute(name) {
    name = badAttr(String(name));
    return new Attr(null, this instanceof XMLDocument ? name : name.toLowerCase(), '');
  }
  _element(id, namespace, tag) {
    const Type =
        namespace === XHTML
          ? (htmlTypes.get(tag.replace(/^.*:/, '')) ?? HTMLElement)
          : namespace === SVG
            ? tag === 'svg'
              ? SVGSVGElement
              : SVGElement
            : Element,
      node = new Type(id, tag),
      colon = tag.indexOf(':');
    node.namespaceURI = namespace || null;
    node.nodeName = node.tagName = tag;
    if (colon > 0) {
      node.prefix = tag.slice(0, colon);
      node.localName = tag.slice(colon + 1);
    }
    return owned(this, node);
  }
  createElementNS(namespace, tag) {
    namespace = namespace == null ? null : String(namespace);
    tag = String(tag);
    const colon = tag.indexOf(':'),
      prefix = colon < 0 ? null : tag.slice(0, colon);
    if (!colon || colon === tag.length - 1) throw new DOMException('Invalid tag', 'InvalidCharacterError');
    if (
      (prefix !== null && !namespace) ||
      (prefix === 'xml' && namespace !== XML) ||
      (tag === 'xmlns' || prefix === 'xmlns') !== (namespace === XMLNS)
    )
      throw new DOMException('Invalid namespace', 'NamespaceError');
    if (tag[0] === '#') throw new DOMException('Invalid tag', 'InvalidCharacterError');
    if (namespace === XHTML && !(this instanceof XMLDocument)) return this.createElement(tag);
    return this._element(create(tag), namespace, tag);
  }
  createTextNode(text) {
    return owned(this, wrap(create('#text', String(text))));
  }
  createComment(text) {
    return owned(this, wrap(create('#comment', String(text))));
  }
  createCDATASection(data) {
    if (!(this instanceof XMLDocument))
      throw new DOMException('HTML documents have no CDATA sections', 'NotSupportedError');
    return owned(this, new CDATASection(create('#text', String(data))));
  }
  createProcessingInstruction(target, data) {
    return owned(this, new ProcessingInstruction(create('#comment', String(data)), String(target)));
  }
  createDocumentFragment() {
    return owned(this, wrap(create('#fragment')));
  }
  createRange() {
    return new Range();
  }
  get implementation() {
    return (this._implementation ??= {
      createDocumentType: (name, publicId, systemId) => {
        name = String(name);
        if (!/^[A-Za-z_][\w.-]*(:[A-Za-z_][\w.-]*)?$/.test(name))
          throw new DOMException('Invalid doctype name', 'InvalidCharacterError');
        publicId = String(publicId);
        systemId = String(systemId);
        return wrap(create('#doctype', publicId || systemId ? [name, publicId, systemId].join('\0') : name));
      },
      createHTMLDocument: title => {
        const doc = new DOMParser().parseFromString(
          '<!doctype html><html><head></head><body></body></html>',
          'text/html'
        );
        if (title !== undefined) doc.title = title;
        return doc;
      },
      createDocument: (namespace, name, doctype) => {
        const doc = new XMLDocument();
        if (doctype) doc.append(doctype);
        if (name) doc.append(doc.createElementNS(namespace, name));
        return doc;
      },
      hasFeature: () => true
    });
  }
  createEvent(type) {
    const Type = {
      event: Event,
      events: Event,
      htmlevents: Event,
      customevent: CustomEvent,
      uievent: UIEvent,
      uievents: UIEvent,
      focusevent: FocusEvent,
      mouseevent: MouseEvent,
      mouseevents: MouseEvent,
      keyboardevent: KeyboardEvent,
      compositionevent: CompositionEvent,
      dragevent: DragEvent,
      messageevent: MessageEvent,
      storageevent: StorageEvent,
      hashchangeevent: HashChangeEvent,
      beforeunloadevent: BeforeUnloadEvent
    }[String(type).toLowerCase()];
    if (!Type) throw new DOMException('Unsupported event interface', 'NotSupportedError');
    return new Type('');
  }
  importNode(node, deep = false) {
    return owned(this, node.cloneNode(deep));
  }
  adoptNode(node) {
    if (node instanceof Attr) {
      node.ownerElement?.removeAttributeNode(node);
      return node;
    }
    if (node.nodeType === 9) throw new DOMException('A document cannot be adopted', 'NotSupportedError');
    node.remove();
    node._owner = this === document ? undefined : this;
    return node;
  }
  getElementById(id) {
    id = String(id);
    const found = idsWithin(this._m, id);
    return found.length < 2 ? of(found[0]) : find(this._m, rec => rec.attrs?.get('id') === id);
  }
  getElementsByName(name) {
    name = String(name);
    return live(
      this,
      'name ' + name,
      NodeList,
      () => all(this._m, rec => rec.attrs.get('name') === name),
      { root: this._m, tags: ['*'], attrs: ['name'] },
      null
    );
  }
  get body() {
    const html = this._m.kids.find(rec => rec.tag[0] !== '#');
    return html?.tag === 'html'
      ? of(html.kids.find(rec => rec.tag === 'body' || rec.tag === 'frameset'))
      : null;
  }
  get head() {
    const html = this._m.kids.find(rec => rec.tag[0] !== '#');
    return html?.tag === 'html' ? of(html.kids.find(rec => rec.tag === 'head')) : null;
  }
  get documentElement() {
    return of(this._m.kids.find(rec => rec.tag[0] !== '#'));
  }
  get activeElement() {
    return within(active, this) ?? this.body ?? this.documentElement;
  }
  get defaultView() {
    return this === document ? globalThis : null;
  }
  get baseURI() {
    const href = location.href;
    if (!rare.base) return href;
    if (this._baseAt !== version || this._baseFrom !== href) {
      const base = find(this._m, rec => rec.tag === 'base' && rec.attrs.has('href'));
      this._baseAt = version;
      this._baseFrom = href;
      try {
        this._base = base ? new URL(base.getAttribute('href'), href).href : href;
      } catch {
        this._base = href;
      }
    }
    return this._base;
  }
  get URL() {
    return this === document ? location.href : 'about:blank';
  }
  get documentURI() {
    return this.URL;
  }
  get location() {
    return this === document ? location : null;
  }
  get characterSet() {
    return 'UTF-8';
  }
  get charset() {
    return 'UTF-8';
  }
  get inputEncoding() {
    return 'UTF-8';
  }
  get referrer() {
    return '';
  }
  get domain() {
    return this === document ? location.hostname : '';
  }
  get lastModified() {
    const d = new Date(),
      p = n => String(n).padStart(2, '0');
    return `${p(d.getMonth() + 1)}/${p(d.getDate())}/${d.getFullYear()} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
  }
  get designMode() {
    return 'off';
  }
  set designMode(_) {}
  // Cookies live in memory, like a private session with no server.
  get cookie() {
    return this === document
      ? [...cookies].map(([name, value]) => (name ? name + '=' + value : value)).join('; ')
      : '';
  }
  set cookie(value) {
    const [pair, ...attrs] = String(value).split(';'),
      at = pair.indexOf('='),
      name = at < 0 ? '' : pair.slice(0, at).trim(),
      expired = attrs.some(attr => {
        const [key, text = ''] = attr.split('=').map(part => part.trim());
        return /^max-age$/i.test(key)
          ? Number(text) <= 0
          : /^expires$/i.test(key) && Date.parse(text) <= Date.now();
      });
    if (this !== document) return;
    if (expired) cookies.delete(name);
    else cookies.set(name, (at < 0 ? pair : pair.slice(at + 1)).trim());
  }
  get contentType() {
    return 'text/html';
  }
  get scrollingElement() {
    return this.documentElement;
  }
  get readyState() {
    return this === document ? readyState : 'complete';
  }
  get currentScript() {
    return this === document ? currentScript : null;
  }
  get compatMode() {
    return !(this instanceof XMLDocument) && (this._quirks ??= quirks(this.doctype))
      ? 'BackCompat'
      : 'CSS1Compat';
  }
  get doctype() {
    return of(this._m.kids.find(rec => rec.tag === '#doctype'));
  }
  get visibilityState() {
    return 'visible';
  }
  get hidden() {
    return false;
  }
  get title() {
    return ((rare.title && find(this._m, rec => rec.tag === 'title')?.textContent) || '')
      .replace(/[\t\n\f\r ]+/g, ' ')
      .replace(/^ | $/g, '');
  }
  set title(value) {
    let title = rare.title ? find(this._m, rec => rec.tag === 'title') : null;
    if (!title) {
      let head = this.head;
      if (!head) {
        head = this.createElement('head');
        (this.documentElement ?? this).prepend(head);
      }
      title = this.createElement('title');
      head.append(title);
    }
    title.textContent = String(value);
  }
  getSelection() {
    return selection;
  }
  hasFocus() {
    return windowFocused;
  }
  createTreeWalker(root, whatToShow, filter) {
    return new TreeWalker(root, whatToShow, filter);
  }
  createNodeIterator(root, whatToShow, filter) {
    return new NodeIterator(root, whatToShow, filter);
  }
  caretRangeFromPoint(x, y) {
    const node = wrap(call('dom.hitTest', x, y, true, true));
    if (!node) return null;
    const range = this.createRange();
    range.setStart(node, node.nodeType === 3 ? textCall('dom.textIndex', node._id, x, y) : 0);
    range.collapse(true);
    return range;
  }
  caretPositionFromPoint(x, y) {
    const range = this.caretRangeFromPoint(x, y);
    return range ? { offsetNode: range.startContainer, offset: range.startOffset } : null;
  }
  elementFromPoint(x, y) {
    const node = hitAt(x, y);
    return node && retarget(node, this);
  }
  elementsFromPoint(x, y) {
    laidOut();
    const list = [...new Set(call('dom.hitTest', x, y).map(id => retarget(wrap(id), this)))],
      root = document.documentElement;
    if (root && !list.includes(root) && x >= 0 && y >= 0 && x < innerWidth && y < innerHeight)
      list.push(root);
    return list;
  }
  get fullscreenElement() {
    return within(fullscreens.at(-1), this);
  }
  get fullscreenEnabled() {
    return true;
  }
  get fullscreen() {
    return !!this.fullscreenElement;
  }
  exitFullscreen() {
    return fullscreens.length
      ? exitFullscreen(false)
      : Promise.reject(new TypeError('The document is not in fullscreen'));
  }
  get webkitFullscreenElement() {
    return this.fullscreenElement;
  }
  get webkitCurrentFullScreenElement() {
    return this.fullscreenElement;
  }
  get webkitFullscreenEnabled() {
    return true;
  }
  get webkitIsFullScreen() {
    return this.fullscreen;
  }
  webkitExitFullscreen() {
    return this.exitFullscreen();
  }
  webkitCancelFullScreen() {
    return this.exitFullscreen();
  }
}
class XMLDocument extends Document {
  constructor(type = 'application/xml') {
    super();
    xmlDocuments++;
    this._type = type;
  }
  get contentType() {
    return this._type;
  }
  get body() {
    return this.documentElement?.namespaceURI === XHTML ? super.body : null;
  }
}
let xmlDocuments = 0;
const inXML = node => xmlDocuments > 0 && node.getRootNode() instanceof XMLDocument;
DocumentFragment.prototype.getElementById = Document.prototype.getElementById;
const cookies = new Map();
for (const [name, selector, tags, attrs] of [
  ['forms', 'form', ['form']],
  ['images', 'img', ['img']],
  ['links', 'a[href], area[href]', ['a', 'area'], ['href']],
  ['scripts', 'script', ['script']],
  ['anchors', 'a[name]', ['a'], ['name']],
  ['embeds', 'embed', ['embed']],
  ['plugins', 'embed', ['embed']]
])
  Object.defineProperty(Document.prototype, name, {
    configurable: true,
    get() {
      return live(this, name, HTMLCollection, () => this.querySelectorAll(selector), {
        root: this._m,
        tags,
        attrs
      });
    }
  });
class ParentNode {
  get children() {
    return (this._elements ??=
      liveList(this, 1) ?? listOf(HTMLCollection, this._m.kids.filter(rec => rec.tag[0] !== '#').map(of)));
  }
  get childElementCount() {
    let count = 0;
    for (const kid of this._m.kids) if (kid.tag[0] !== '#') count++;
    return count;
  }
  get firstElementChild() {
    return of(this._m.kids.find(rec => rec.tag[0] !== '#'));
  }
  get lastElementChild() {
    return of(this._m.kids.findLast(rec => rec.tag[0] !== '#'));
  }
  append(...children) {
    insertNodes(this, convert(children), null);
  }
  prepend(...children) {
    const nodes = convert(children),
      before = viable(this.firstChild, nodes);
    insertNodes(this, nodes, before);
  }
  replaceChildren(...children) {
    const nodes = convert(children);
    replaceAll(this, removed => {
      release(this);
      detach(this._m);
      op(1, this._id, '');
      removed();
      quiet++;
      try {
        for (const node of nodes) this.insertBefore(node, null);
      } finally {
        quiet--;
      }
    });
  }
  moveBefore(node, child) {
    if (
      !(node instanceof Node) ||
      node.nodeType === 9 ||
      node.nodeType === 11 ||
      node.getRootNode({ composed: true }) !== this.getRootNode({ composed: true })
    )
      throw new DOMException('Cannot move the node here', 'HierarchyRequestError');
    reactionDepth++;
    moving = true;
    try {
      this.insertBefore(node, child);
    } finally {
      moving = false;
      leave();
    }
  }
  querySelector(selector) {
    selector = String(selector);
    const found = idSelector.test(selector) && idsWithin(this._m, selector.slice(1));
    return found?.length < 2 ? of(found[0]) : wrap(selectors('dom.queryWithin', this._id, selector, true));
  }
  querySelectorAll(selector) {
    selector = String(selector);
    const found = idSelector.test(selector) && idsWithin(this._m, selector.slice(1));
    return listOf(
      NodeList,
      found?.length < 2 ? found.map(of) : selectors('dom.queryWithin', this._id, selector).map(wrap)
    );
  }
  getElementsByTagName(name) {
    name = String(name);
    const lower = name.toLowerCase();
    return live(
      this,
      'tag ' + name,
      HTMLCollection,
      () => all(this._m, rec => name === '*' || rec.tag === lower || rec.tag === name),
      { root: this._m, tags: new Set([lower, name]), drops: true }
    );
  }
  getElementsByTagNameNS(namespace, name) {
    namespace ||= null;
    name = String(name);
    return live(
      this,
      `ns ${namespace} ${name}`,
      HTMLCollection,
      () =>
        all(this._m, rec => name === '*' || rec.tag.endsWith(name)).filter(
          node =>
            (name === '*' || node.localName === name) &&
            (namespace === '*' || node.namespaceURI === namespace)
        ),
      { root: this._m, tags: ['*'], drops: true }
    );
  }
  getElementsByClassName(names) {
    names = String(names)
      .split(/[\t\n\f\r ]+/)
      .filter(Boolean);
    const has = rec => {
      const value = rec.attrs.get('class');
      if (!value) return false;
      if (names.length === 1 && value === names[0]) return true;
      for (const name of names) if (!value.includes(name)) return false;
      const own = value.split(/[\t\n\f\r ]+/);
      return names.every(name => own.includes(name));
    };
    return live(
      this,
      'class ' + names.join(' '),
      HTMLCollection,
      () => (names.length ? all(this._m, has) : []),
      { root: this._m, classes: names, drops: true }
    );
  }
}
const { constructor: _, ...parentNode } = Object.getOwnPropertyDescriptors(ParentNode.prototype);
for (const Type of [Element, Document, DocumentFragment]) Object.defineProperties(Type.prototype, parentNode);
