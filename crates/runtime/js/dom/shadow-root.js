class ShadowRoot extends DocumentFragment {
  get innerHTML() {
    return serialize(this._m, true);
  }
  set innerHTML(value) {
    setHTML(this, value);
  }
  getHTML() {
    return this.innerHTML;
  }
  setHTMLUnsafe(html) {
    this.innerHTML = html;
    attachDeclarative();
  }
  get activeElement() {
    return within(active, this);
  }
  get fullscreenElement() {
    return within(fullscreens.at(-1), this);
  }
  get styleSheets() {
    return styleSheetsOf(this);
  }
  elementFromPoint(x, y) {
    return Document.prototype.elementFromPoint.call(this, x, y);
  }
  elementsFromPoint(x, y) {
    return Document.prototype.elementsFromPoint.call(this, x, y);
  }
}
// `define` resolves `whenDefined` before the upgrades it queued run, so a throwing upgrade can't leave it pending.
// Tags with a `-` that any record had, so `define` skips the document walk when no element can upgrade.
const customTags = new Set();
const customElements = {
  define: scoped((name, Type) => {
    if (typeof Type !== 'function') throw new TypeError('Expected a constructor');
    if (
      !/^[a-z][a-z0-9._-]*-[a-z0-9._-]*$/.test(name) ||
      /^(annotation-xml|color-profile|font-face(-src|-uri|-format|-name)?|missing-glyph)$/.test(name)
    )
      throw new DOMException(`'${name}' is not a valid custom element name`, 'SyntaxError');
    if (definitions.has(name) || defined.has(Type))
      throw new DOMException('Invalid custom element definition', 'NotSupportedError');
    const observed = new Set(
      typeof Type.prototype.attributeChangedCallback === 'function'
        ? Array.from(Type.observedAttributes ?? [], String)
        : []
    );
    wake(tagReaders.get('-'), document._m);
    definitions.set(name, Type);
    defined.set(Type, { name, observed });
    if (customTags.has(name)) reactions(document._m, undefined, name);
    for (const resolve of definitionsWaiting.get(name) ?? []) resolve(Type);
    definitionsWaiting.delete(name);
  }),
  get(name) {
    return definitions.get(name);
  },
  getName(Type) {
    return defined.get(Type)?.name ?? null;
  },
  whenDefined(name) {
    if (definitions.has(name)) return Promise.resolve(definitions.get(name));
    return new Promise(resolve => {
      const pending = definitionsWaiting.get(name) ?? [];
      pending.push(resolve);
      definitionsWaiting.set(name, pending);
    });
  },
  upgrade: scoped(root => {
    if (definitions.size) reactions(root._m);
  })
};
