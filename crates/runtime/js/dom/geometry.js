// Keep mirror arrays private. Retain constructors and avoid prototype getters. A nonzero first float means
// Rust moved the buffer.
const F32 = Float32Array,
  U8 = Uint8Array;
let geometry = new F32(1),
  marks,
  moves = new F32(1),
  limit = 0,
  flagged = -1;
geometry[0] = 1;
let observing = false;
const changes = () => (stale &&= geometry[2] === staleAt);
const pending = () => {
  scrolled &&= geometry[2] === scrolledAt;
  return changes() || scrolled;
};
const layout = () => {
  if ((pending() || geometry[3]) && !observing) {
    stale = scrolled = false;
    laid = true;
    call('dom.reflow');
  }
  if (geometry[0]) {
    const buffer = host('dom.layout', true),
      capacity = new F32(buffer, 0, 4)[1];
    limit = 4 + capacity * 8;
    geometry = new F32(buffer, 0, limit);
    marks = new U8(buffer, limit * 4, capacity);
    moves = new F32(buffer, limit * 4 + capacity, 4);
  }
  return geometry;
};
// Text that the last layout did not place, like text far from the view, gets a layout when a script reads it.
const textCall = (op, ...args) => {
  let result = call(op, ...args);
  if (result === null) {
    stale = true;
    staleAt = geometry[2];
    layout();
    result = call(op, ...args) ?? (op === 'dom.textRect' ? [] : 0);
  }
  return result;
};
// As in Chrome, the contents that a box skips get a layout when a script reads their geometry.
const slot = node => {
  layout();
  const i = 4 + node._id * 8;
  if (
    i >= limit ||
    (marks[node._id] & 16 &&
      !(
        !observing &&
        node.isConnected &&
        call('dom.skipped', node._id, true) > 0 &&
        ((stale = true), (staleAt = geometry[2]), layout(), !(marks[node._id] & 16))
      ))
  )
    return -1;
  if (node._placed !== version) {
    if (!node.isConnected) return -1;
    node._placed = version;
  }
  return i;
};
const metric = (node, k) => {
  const i = slot(node);
  return i < 0 ? 0 : geometry[i + k];
};
// A box that was never scrolled reads 0 without a layout. A scroll offset doesn't need a layout of the boxes that
// it or a transform moved, so while the page has no other change it comes from the mirror.
const scrollOf = (node, k) => {
  if (!observing && !geometry[0] && !changes()) {
    if (scrollsRead !== geometry[2]) {
      host('dom.layout', false);
      if (scrollsRead === -1) microtask(() => (scrollsRead = -1));
      scrollsRead = geometry[2];
    }
    const id = rootElement(node) ? 0 : node._id,
      i = 4 + id * 8;
    if (i < limit && !(marks[id] & 16)) return marks[id] & 2 ? geometry[i + k] : 0;
  }
  if (rootElement(node)) node = document;
  else if ((pending() || geometry[3]) && !observing && !call('dom.scrolled', node._id)) return 0;
  return metric(node, k);
};
// As in Chrome, a scroll lays out a box that was no scroll box in the last layout, so it scrolls only if it can,
// and its offset stays in its range.
const scrollTo = (node, left, top, behavior = null, by = null) => {
  const fresh = !rootElement(node) && !(marks?.[node._id] & 2);
  if (fresh) layout();
  if (moves[2]) {
    const z = zoomOf(node);
    if (left !== null) left *= z;
    if (top !== null) top *= z;
  }
  const offset = call('dom.scroll', node._id, left, top, behavior, by);
  if (fresh) layout();
  return offset;
};
// Do not cache client boxes from observer reads: they use the previous frame's styles.
const client = node => {
  if (slot(node) < 0) return [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  if (observing) return call('dom.client', node._id, true);
  const cached = node._client;
  if (cached?.[15] === geometry[2] && cached[16] === version) return cached;
  return (node._client = [...call('dom.client', node._id), geometry[2], version]);
};
// Only scroll boxes have a scroll range, so other boxes take the border boxes of their children as their
// scrollable overflow, then their end padding.
// Layout is in zoomed pixels, and the offset, client and scroll values of a box in CSS pixels of its zoom.
const zoomOf = node => (moves[2] && !rootElement(node) ? client(node)[13] || 1 : 1);
// Like Chrome, a zoomed scroll offset is whole CSS pixels.
const unzoom = (node, offset) => {
  const z = zoomOf(node);
  return z === 1 ? offset : Math.round(offset / z);
};
const extent = (node, axis) => {
  if (rootElement(node)) {
    layout();
    return host('dom.viewport', axis, document.compatMode === 'BackCompat');
  }
  const box = client(node),
    i = slot(node),
    z = zoomOf(node);
  const inner = box[2 + axis] - ((axis && box[14]) || 0);
  if (i < 0 || marks[node._id] & 2) return Math.round((inner + (i < 0 ? 0 : geometry[i + 6 + axis])) / z);
  // The bounds of the children of a scaled box are scaled too, so its own size is used.
  if (marks[node._id] & 128 && (box[8] !== geometry[i + 2] || box[9] !== geometry[i + 3]))
    return Math.round(box[2 + axis] / z);
  if (
    !box[2] &&
    !box[3] &&
    !box[4] &&
    !box[5] &&
    !box[6] &&
    !box[7] &&
    /^(inline|contents)$/.test(getComputedStyle(node).display)
  )
    return 0;
  // The overflow holds until the page, a layout or a style changes.
  let seen = node._extent;
  if (seen?.[0] !== version || seen[1] !== moves[0] || seen[2] !== moves[1])
    seen = node._extent = [version, moves[0], moves[1]];
  if (seen[3 + axis] === undefined) {
    const start = geometry[i + axis] + box[axis];
    // A right-to-left box overflows to its left, so its width counts from its right side.
    seen[3 + axis] = call(
      'dom.overflow',
      node._id,
      axis,
      start,
      !axis && getComputedStyle(node).direction === 'rtl' ? start + box[2] : null
    );
  }
  const end = seen[3 + axis];
  return Math.round(Math.max(inner, end && end - box[2 + axis] + inner + box[5 + axis]) / z);
};
const offset = (node, axis) => {
  if (slot(node) < 0 || node === document.body) return 0;
  const own = (moves[3] || marks[node._id] & 128) && client(node);
  const start = node.getBoundingClientRect()[axis ? 'top' : 'left'] + (own ? own[10 + axis] : 0),
    parent = node.offsetParent;
  // Offsets are layout positions, so the scroll offsets of the boxes up to the offset parent don't count.
  let scrolled = 0;
  for (let p = node.parentElement; p && p !== parent; p = p.parentElement)
    if (marks[p._id] & 2) scrolled += metric(p, 4 + axis);
  if (!parent || (parent.localName === 'body' && !(marks[parent._id] & 8)))
    return Math.round((start + metric(document, 4 + axis) + scrolled) / zoomOf(node));
  if (marks[parent._id] & 2) scrolled += metric(parent, 4 + axis);
  const box = client(parent);
  // Warning: like Chrome, the offsets of an absolute box in a fieldset count from the box below the legend, less the border.
  const band =
    parent.localName === 'fieldset' && /^(absolute|fixed)$/.test(getComputedStyle(node).position)
      ? box[axis] + (axis && box[14])
      : 0;
  return Math.round(
    (start -
      parent.getBoundingClientRect()[axis ? 'top' : 'left'] -
      ((own && own[12] === 2) || box[12] ? box[10 + axis] : 0) -
      box[axis] -
      band +
      scrolled) /
      zoomOf(node)
  );
};
const owned = (doc, node) => {
  if (doc !== document) node._owner = doc;
  return node;
};
const rootElement = node => node._m.tag === 'html' && node._m.up === records[0];
// The viewport without the scroll bars of the page.
const viewSize = () => {
  layout();
  const [width, height, , , bars] = host('dom.viewport');
  return [width - bars[1], height - bars[0]];
};
