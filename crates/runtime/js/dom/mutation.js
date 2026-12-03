const rawText = /^(style|script|xmp|iframe|noembed|noframes|plaintext|noscript)$/,
  voids = /^(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)$/,
  escapes = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', '\u00a0': '&nbsp;' };
const textEscape = /[&<>\u00a0]/,
  attrEscape = /[&"<>\u00a0]/;
// Tags whose copies need their wrapper: form state, media, frames, templates, slots and attribute side effects.
const copied =
  /^(input|select|textarea|option|optgroup|button|fieldset|output|form|label|details|dialog|slot|template|img|video|audio|canvas|iframe|webview|terminal)$/;
const integration = /^(foreignObject|desc|title)$/,
  inSvg = rec => !!rec && rec.tag[0] !== '#' && of(rec) instanceof SVGElement && !integration.test(rec.tag);
// Use a stack, not recursion: deep trees overflow the JavaScript stack.
const serialize = (root, inner = false) => {
  const stack = inner ? [] : [root, inSvg(root.up), -1];
  if (inner) for (let i = root.kids.length, svg = inSvg(root); i--;) stack.push(root.kids[i], svg, -1);
  let out = '';
  while (stack.length) {
    const start = stack.pop(),
      svg = stack.pop(),
      rec = stack.pop(),
      tag = rec.tag;
    if (start >= 0) {
      if (out.length === start) out += own(rec);
      out += '</' + tag + '>';
      continue;
    }
    if (tag === '#text') {
      const text = own(rec);
      out +=
        (!svg && rec.up && rawText.test(rec.up.tag)) || !textEscape.test(text)
          ? text
          : text.replace(/[&<>\u00a0]/g, c => escapes[c]);
      continue;
    }
    if (tag === '#comment') {
      out += '<!--' + rec.text + '-->';
      continue;
    }
    if (tag === '#doctype') {
      out += '<!DOCTYPE ' + own(rec).split('\0')[0] + '>';
      continue;
    }
    if (tag[0] !== '#') {
      let attrs = '';
      for (let i = 0, list = rec.attrs.list; i < list.length; i += 2) {
        const value = list[i + 1];
        attrs +=
          ' ' +
          list[i] +
          '="' +
          (attrEscape.test(value) ? value.replace(/[&"<>\u00a0]/g, c => escapes[c]) : value) +
          '"';
      }
      out += '<' + tag + attrs + '>';
      if (voids.test(tag)) continue;
      if (tag === 'template') {
        out += of(rec).innerHTML + '</template>';
        continue;
      }
      stack.push(rec, svg, out.length);
    }
    for (let i = rec.kids.length, content = (svg || tag === 'svg') && !integration.test(tag); i--;)
      stack.push(rec.kids[i], content, -1);
  }
  return out;
};
const reactionQueue = [];
let reactionDepth = 0,
  reactionStart = 0;
const enqueue = (node, reaction) => {
  (node._reactions ??= []).push(reaction);
  reactionQueue.push(node);
  if (!reactionDepth) {
    reactionDepth++;
    leave();
  }
};
const leave = () => {
  if (--reactionDepth || reactionQueue.length <= reactionStart) return;
  const start = reactionStart;
  for (let i = start; i < reactionQueue.length; i++) {
    const node = reactionQueue[i],
      list = node._reactions;
    while (list.length) {
      const reaction = list.shift();
      reactionStart = reactionQueue.length;
      try {
        if (typeof reaction === 'function') upgrade(node, reaction);
        else node[reaction[0]]?.(...reaction.slice(1));
      } catch (error) {
        report(error);
      }
    }
  }
  reactionQueue.length = reactionStart = start;
};
const scoped = fn =>
  function (...args) {
    reactionDepth++;
    try {
      return fn.apply(this, args);
    } finally {
      leave();
    }
  };
const reactions = (root, name, only) => {
  const stack = [root],
    leaving = name === 'disconnectedCallback';
  while (stack.length) {
    const rec = stack.pop(),
      Type = (!only || rec.tag === only) && definitions.get(rec.tag),
      node = Type && (leaving ? rec.ref?.deref() : of(rec));
    if (node && !node._failed) {
      if (!(node instanceof Type)) {
        if (!leaving) enqueue(node, Type);
      } else if (name === 'formDisabledCallback') {
        if (node._face) faceChanged(node);
      } else if (name === 'connectedMoveCallback' && typeof node[name] !== 'function') {
        enqueue(node, ['disconnectedCallback']);
        enqueue(node, ['connectedCallback']);
      } else {
        if (name && typeof node[name] === 'function') enqueue(node, [name]);
        if (faces && node._face) faceChanged(node, leaving ? root : null);
      }
    }
    if (rec.tag !== 'template') for (let i = rec.kids.length; i--;) stack.push(rec.kids[i]);
    if (rec.shadow) stack.push(rec.shadow);
  }
};
const upgrade = (node, Type) => {
  if (node instanceof Type || node._failed) return;
  constructing = { node };
  try {
    new Type();
  } catch (error) {
    node._failed = true;
    node._reactions.length = 0;
    throw error;
  } finally {
    constructing = null;
  }
  flag(node, 64, true);
  if (Type.formAssociated) {
    faces++;
    node._face = true;
    flag(node, 512, true);
  }
  const observed = defined.get(Type)?.observed;
  if (observed?.size)
    for (let i = 0, list = node._m.attrs.list; i < list.length; i += 2)
      if (observed.has(list[i]))
        node._reactions.push(['attributeChangedCallback', list[i], null, list[i + 1]]);
  if (node.isConnected) node._reactions.push(['connectedCallback']);
  if (node._face) faceChanged(node);
};
// Form-associated custom elements: tell one when its form or its disabled state changes.
let faces = 0;
// A node that leaves its place with `top` has only the ancestors up to `top`.
const faceChanged = (node, top) => {
  const form = formOf(node, top),
    off = disabled(node, top);
  if (form !== (node._form ?? null)) {
    node._form = form;
    enqueue(node, ['formAssociatedCallback', form]);
  }
  if (off !== !!node._off) {
    node._off = off;
    enqueue(node, ['formDisabledCallback', off]);
  }
};
const slotChanges = new Set();
const queueSlot = slot => {
  if (!slotChanges.size)
    queueMicrotask(() => {
      const slots = [...slotChanges];
      slotChanges.clear();
      for (const slot of slots) dispatch(slot, new Event('slotchange', { bubbles: true }));
    });
  slotChanges.add(slot);
};
const slotted = (host, name) =>
  host._m.kids.some(
    kid => (kid.attrs?.get('slot') ?? '') === name && (kid.tag[0] !== '#' || kid.tag === '#text')
  );
const signal = (host, child, name = child._m.attrs?.get('slot') ?? '') => {
  if (!host?._shadow || (child._m.tag[0] === '#' && child._m.tag !== '#text')) return;
  const slot = slotNamed(host._shadow, name);
  if (slot) queueSlot(slot);
};
const slotsIn = (root, rec, self = false) => {
  if (!(root instanceof ShadowRoot) || !root.host._m.kids.length) return;
  const test = slot => {
    if (slot.tag === 'slot' && slotted(root.host, slot.attrs.get('name') ?? '')) queueSlot(of(slot));
    return false;
  };
  if (self) test(rec);
  find(rec, test);
};
// Visit only ranges at affected nodes: garbage ranges remain until GC.
const anchors = new Map(),
  iterators = new Set();
let rangeSync = false;
const place = (range, start, node, offset) => {
  const old = start ? range._sc : range._ec;
  if (start) {
    range._sc = node;
    range._so = offset;
  } else {
    range._ec = node;
    range._eo = offset;
  }
  if (range._lit) {
    for (const highlight of range._lit) highlight._dirty.add(range);
    queueHighlights();
  }
  if (old === node) return;
  const set = old !== range._sc && old !== range._ec && anchors.get(old._m);
  if (set) {
    set.delete(range._ref);
    if (!set.size) anchors.delete(old._m);
  }
  let own = anchors.get(node._m);
  if (!own) anchors.set(node._m, (own = new Set()));
  own.add(range._ref);
};
const each = (rec, fn) => {
  const set = anchors.get(rec);
  if (!set) return;
  for (const ref of set) {
    const range = ref.deref();
    if (!range) {
      set.delete(ref);
      continue;
    }
    if (fn(range) && selection?.ranges[0] === range && !rangeSync) {
      rangeSync = true;
      queueMicrotask(() => {
        rangeSync = false;
        if (selection.ranges[0]?.startContainer.isConnected) {
          selection._x = undefined;
          selection._send(true);
          selectionChanged();
        }
      });
    }
  }
  if (!set.size) anchors.delete(rec);
};
const inside = (root, fn) => {
  if (anchors.size <= 32) {
    for (const rec of anchors.keys()) {
      let up = rec;
      while (up && up !== root) up = up.up;
      if (up) each(rec, range => fn(range, rec));
    }
    return;
  }
  const stack = [root];
  while (stack.length) {
    const rec = stack.pop();
    if (anchors.has(rec)) each(rec, range => fn(range, rec));
    for (const kid of rec.kids) stack.push(kid);
  }
};
const shift = (range, rec, test, node, to) => {
  let moved = false;
  if (range._sc._m === rec && test(range._so)) {
    place(range, true, node, to(range._so));
    moved = true;
  }
  if (range._ec._m === rec && test(range._eo)) {
    place(range, false, node, to(range._eo));
    moved = true;
  }
  return moved;
};
const always = () => true;
const rangesRemove = (parent, child, index) => {
  if (iterators.size) iteratorsRemove(child);
  if (!anchors.size) return;
  inside(child._m, (range, rec) => shift(range, rec, always, parent, () => index));
  each(parent._m, range =>
    shift(
      range,
      parent._m,
      at => at > index,
      parent,
      at => at - 1
    )
  );
};
// `parent` held the removed tree, so the blur of a removed focused element still reaches the document, as in browsers.
const forgetRemoved = (parent, next) => {
  if (topLayer.length || dialogs.length) {
    if (fullscreens.some(node => !node.isConnected)) exitFullscreen(true);
    for (const node of [...topLayer, ...dialogs])
      if (!node.isConnected) {
        if (node._popover) hidePopover(node, false, false);
        if (dialogs.includes(node)) closeDialog(node);
      }
  }
  if (pointerCapture && !pointerCapture.isConnected) pointerCapture = null;
  if (gotCapture && !gotCapture.isConnected) {
    gotCapture = null;
    dispatch(
      document,
      trusted(
        new PointerEvent('lostpointercapture', {
          pointerId: 1,
          pointerType: 'mouse',
          isPrimary: true,
          bubbles: true,
          composed: true
        })
      )
    );
  }
  if (parent && navStart && (!navStart[0].isConnected || (navStart[1] && !navStart[1].isConnected)))
    navStart = [parent, next && of(next)];
  if (!active || active.isConnected) return;
  finishComposition();
  // As in Chrome, Tab goes on from the place of the removed element.
  const previous = active,
    ancestors = () => (parent?.isConnected ? [...path(previous), ...path(parent)] : undefined);
  active = null;
  navStart = parent ? [parent, next && of(next)] : null;
  call('dom.focus', []);
  if (windowFocused) {
    dispatch(previous, new FocusEvent('blur', { view: window, composed: true }), ancestors());
    dispatch(
      previous,
      new FocusEvent('focusout', { view: window, bubbles: true, composed: true }),
      ancestors()
    );
  }
};
const watched = node => {
  if (observers.size && !quiet)
    for (let own = node._m, rec = own; rec; rec = rec.up) {
      const set = rec.watched && rec.ref.deref()?._observers;
      if (set)
        for (const observer of set) {
          const options = observer.targets.get(rec.ref);
          if (options?.childList && (rec === own || options.subtree)) return true;
        }
    }
  return false;
};
const ignore = () => {};
// Call removed after both trees detach the old children, before reinserted children run connected
// callbacks.
const replaceAll = scoped((node, replace) => {
  const rec = node._m;
  const observed = watched(node);
  if (!rec.kids.length && !observed && !shadows) {
    replace(ignore);
    if (requiredSelects) optionsChanged(rec);
    return;
  }
  // A wrapper keeps its removed subtree in the arena until a GC, so only an observer's record wraps the old children.
  const kids = definitions.size > 0 && node.isConnected ? rec.kids.slice() : [],
    old = observed ? rec.kids.map(of) : [];
  if (rec.kids.length) {
    if (node._shadow) for (const kid of rec.kids) signal(node, of(kid));
    if (iterators.size) iteratorsRemove(node, true);
    if (anchors.size)
      inside(rec, (range, at) => shift(range, at, at === rec ? offset => offset > 0 : always, node, () => 0));
  }
  let pending = kids.length > 0;
  const removed = () => {
    if (pending) {
      pending = false;
      for (const kid of kids) reactions(kid, 'disconnectedCallback');
    }
  };
  replace(removed);
  removed();
  if (requiredSelects) optionsChanged(rec);
  forgetRemoved(node);
  if (shadows) {
    if (node._shadow) for (const kid of rec.kids) signal(node, of(kid));
    slotsIn(node.getRootNode(), rec);
  }
  if (observed && (old.length || rec.kids.length))
    change({
      type: 'childList',
      target: node,
      removedNodes: listOf(NodeList, old),
      addedNodes: listOf(NodeList, rec.kids.map(of))
    });
});
const convert = children =>
  children.map(child => (child instanceof Node ? child : document.createTextNode(String(child))));
const viable = (node, nodes) => {
  while (node && nodes.includes(node)) node = node.nextSibling;
  return node;
};
const insertNodes = scoped((parent, nodes, before, replaced = null) => {
  if (parent.nodeType === 9 && replaced && !nodes.includes(replaced)) {
    parent.removeChild(replaced);
    replaced = null;
  }
  if (!observers.size || quiet || (nodes.length < 2 && !replaced)) {
    for (const node of nodes) parent.insertBefore(node, before);
    if (replaced && !nodes.includes(replaced) && replaced.parentNode === parent) parent.removeChild(replaced);
    return;
  }
  nodes = nodes.flatMap(node => (node.nodeType === 11 ? node._m.kids.map(of) : [node]));
  for (const node of nodes) node.parentNode?.removeChild(node);
  const removed = replaced?.parentNode === parent ? [replaced] : [],
    previousSibling = removed.length
      ? replaced.previousSibling
      : before
        ? before.previousSibling
        : parent.lastChild;
  quiet++;
  try {
    for (const node of nodes) parent.insertBefore(node, before);
    if (removed.length) parent.removeChild(replaced);
  } finally {
    quiet--;
  }
  if (nodes.length || removed.length)
    change({
      type: 'childList',
      target: parent,
      addedNodes: listOf(NodeList, nodes),
      removedNodes: listOf(NodeList, removed),
      previousSibling,
      nextSibling: before
    });
});
const contextTag = node =>
  !node
    ? 'body'
    : node.namespaceURI === SVG
      ? integration.test(node.localName)
        ? 'body'
        : 'svg'
      : node.localName === 'svg'
        ? 'body'
        : node.localName;
const parseFragment = scoped((source, context) => {
  const fragment = document.createDocumentFragment(),
    tag = contextTag(context);
  if (tag === 'svg') fragment._svg = true;
  if (load(json(call('dom.html', fragment._id, String(source), tag)))) internal.__appsImages(fragment);
  if (definitions.size) reactions(fragment._m);
  return fragment;
});
const setHTML = (node, value, inert = false) =>
  replaceAll(node, removed => {
    const list = json(
      node.nodeType === 1
        ? call('dom.html', node._id, String(value), contextTag(node))
        : call('dom.html', node._id, String(value))
    );
    release(node);
    detach(node._m);
    const media = load(list);
    relist(node._m);
    if (shadows) dropSlots(node._m);
    removed();
    if (!inert) {
      if (media) internal.__appsImages(node);
      if (node._select && !node._network) node._select();
      if (definitions.size) for (const kid of node._m.kids) reactions(kid);
    }
  });
