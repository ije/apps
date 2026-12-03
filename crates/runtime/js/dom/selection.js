class Selection {
  constructor() {
    this.ranges = [];
    this.direction = 'none';
  }
  get anchorNode() {
    return this.ranges[0]?.[this.direction === 'backward' ? 'endContainer' : 'startContainer'] ?? null;
  }
  get anchorOffset() {
    return this.ranges[0]?.[this.direction === 'backward' ? 'endOffset' : 'startOffset'] ?? 0;
  }
  get focusNode() {
    return this.ranges[0]?.[this.direction === 'backward' ? 'startContainer' : 'endContainer'] ?? null;
  }
  get focusOffset() {
    return this.ranges[0]?.[this.direction === 'backward' ? 'startOffset' : 'endOffset'] ?? 0;
  }
  get rangeCount() {
    return this.ranges.length;
  }
  get isCollapsed() {
    return !this.rangeCount || this.ranges[0].collapsed;
  }
  get type() {
    return !this.rangeCount ? 'None' : this.isCollapsed ? 'Caret' : 'Range';
  }
  _setRange(range, direction = 'none', changed = false) {
    const previous = this.ranges[0],
      moved =
        !previous ||
        direction !== this.direction ||
        ['startContainer', 'startOffset', 'endContainer', 'endOffset'].some(
          key => previous[key] !== range[key]
        );
    this.ranges = [range];
    this.direction = direction;
    this._x = undefined;
    if (moved) typing = [];
    if (!changed && !moved) return;
    this._send();
    selectionChanged();
  }
  _send(sync = false) {
    const range = this.ranges[0],
      caret = !!range?.collapsed && !!active?.isContentEditable && active.contains(range.startContainer);
    if (!range) return;
    const nodes = rangeNodes(range).map(({ node, start, end }) => [node._id, start, end]);
    if (caret && !nodes.length) {
      const { startContainer: parent, startOffset: offset } = range,
        child = parent.nodeType === 1 ? (of(parent._m.kids[offset]) ?? parent.lastChild) : null;
      if (child?.localName === 'br') nodes.push([child._id, 0, 0]);
    }
    call('dom.selection', 0, nodes, caret, sync);
  }
  addRange(range) {
    if (!this.rangeCount && range.startContainer.isConnected) this._setRange(range);
  }
  removeRange(range) {
    if (this.ranges[0] !== range) throw new DOMException('Range is not selected', 'NotFoundError');
    this.removeAllRanges();
  }
  getRangeAt(index) {
    if (!this.ranges[index]) throw new DOMException('Invalid range index', 'IndexSizeError');
    return this.ranges[index];
  }
  getComposedRanges({ shadowRoots = [] } = {}) {
    const roots = new Set();
    for (const shadow of shadowRoots) {
      if (!(shadow instanceof ShadowRoot)) throw new TypeError('Expected a ShadowRoot');
      for (let root = shadow; root instanceof ShadowRoot; root = root.host.getRootNode()) roots.add(root);
    }
    if (!this.rangeCount) return [];
    const range = this.ranges[0],
      points = {};
    for (const side of ['start', 'end']) {
      let node = range[side + 'Container'],
        offset = range[side + 'Offset'];
      for (
        let root = node.getRootNode();
        root instanceof ShadowRoot && !roots.has(root);
        root = node.getRootNode()
      ) {
        const host = root.host;
        node = host.parentNode;
        offset = index(host._m) + (side === 'end' ? 1 : 0);
      }
      points[side + 'Container'] = node;
      points[side + 'Offset'] = offset;
    }
    return [new StaticRange(points)];
  }
  removeAllRanges() {
    if (!this.rangeCount) return;
    this.ranges = [];
    this.direction = 'none';
    call('dom.selection', 0, 0, 0);
    selectionChanged();
  }
  empty() {
    this.removeAllRanges();
  }
  collapse(node, offset = 0) {
    if (!node) return this.removeAllRanges();
    const range = new Range();
    range.setStart(node, offset);
    range.collapse(true);
    if (node.isConnected) this._setRange(range);
  }
  setPosition(node, offset) {
    this.collapse(node, offset);
  }
  collapseToStart() {
    if (!this.rangeCount) throw new DOMException('Selection is empty', 'InvalidStateError');
    const range = this.ranges[0];
    this.collapse(range.startContainer, range.startOffset);
  }
  collapseToEnd() {
    if (!this.rangeCount) throw new DOMException('Selection is empty', 'InvalidStateError');
    const range = this.ranges[0];
    this.collapse(range.endContainer, range.endOffset);
  }
  selectAllChildren(node) {
    const range = new Range();
    range.selectNodeContents(node);
    if (node.isConnected) this._setRange(range);
  }
  setBaseAndExtent(anchor, start, focus, end) {
    const range = new Range();
    range.setStart(anchor, start);
    range.setEnd(focus, end);
    if (!anchor.isConnected || anchor.getRootNode() !== focus.getRootNode()) return;
    const order = comparePoints(anchor, start, focus, end);
    if (order > 0) {
      range.setStart(focus, end);
      range.setEnd(anchor, start);
    }
    this._setRange(range, order > 0 ? 'backward' : order < 0 ? 'forward' : 'none');
  }
  extend(node, offset = 0) {
    if (!this.rangeCount) throw new DOMException('Selection is empty', 'InvalidStateError');
    this.setBaseAndExtent(this.anchorNode, this.anchorOffset, node, offset);
  }
  containsNode(node, partial = false) {
    if (!this.rangeCount || node.getRootNode() !== this.anchorNode.getRootNode()) return false;
    const range = this.ranges[0],
      end = characterData(node) ? node.length : node._m.kids.length;
    return partial
      ? range.intersectsNode(node)
      : comparePoints(range.startContainer, range.startOffset, node, 0) <= 0 &&
          comparePoints(range.endContainer, range.endOffset, node, end) >= 0;
  }
  deleteFromDocument() {
    for (const range of this.ranges) range.deleteContents();
  }
  modify(alter, direction, granularity) {
    const to = this._point(alter, direction, granularity);
    if (!to) return;
    if (String(alter).toLowerCase() === 'extend')
      this.setBaseAndExtent(this.anchorNode, this.anchorOffset, to[0], to[1]);
    else this.collapse(to[0], to[1]);
    this._x = to[2];
  }
  // The new focus of modify(), and the x to keep for the next vertical move.
  _point(alter, direction, granularity) {
    [alter, direction, granularity] = [alter, direction, granularity].map(value =>
      String(value).toLowerCase()
    );
    if (
      !this.rangeCount ||
      !/^(move|extend)$/.test(alter) ||
      !/^(forward|backward|left|right)$/.test(direction) ||
      !/^(character|word|sentence|line|paragraph|lineboundary|sentenceboundary|paragraphboundary|documentboundary)$/.test(
        granularity
      )
    )
      return;
    const focus = this.focusNode,
      forward =
        direction === 'forward' ||
        (/^(left|right)$/.test(direction) && (direction === 'right') !== rtlBlock(focus)),
      range = this.ranges[0];
    if (granularity === 'character' && alter === 'move' && !range.collapsed)
      return forward ? [range.endContainer, range.endOffset] : [range.startContainer, range.startOffset];
    let host = focus.nodeType === 1 ? focus : focus.parentElement;
    if (host?.isContentEditable) while (host.parentElement?.isContentEditable) host = host.parentElement;
    else host = null;
    const root = host ?? document.body;
    if (!root) return;
    if (/line|paragraph$/.test(granularity)) layout();
    // Read the text near the focus first, and more of it when a move reaches the edge of what was read.
    for (let window = granularity === 'documentboundary' ? -1 : 8; ; window *= 16) {
      const [text, runs, from, first, last, hidden] = call(
        'dom.caretText',
        root._id,
        !!host,
        focus._id,
        this.focusOffset,
        window < 0 || window > 1e5 ? null : window
      );
      if (from < 0) return;
      const n = text.length;
      const run = i => {
        let lo = 0,
          hi = runs.length / 3 - 1;
        while (lo < hi) {
          const mid = (lo + hi + 1) >> 1;
          if (runs[mid * 3] <= i) lo = mid;
          else hi = mid - 1;
        }
        return lo * 3;
      };
      // The DOM point before (side 0) or after (side 1) the character at i.
      const point = (i, side) => {
        const r = run(i),
          node = runs[r + 1] < 0 ? null : wrap(runs[r + 1]);
        return !node
          ? null
          : runs[r + 2] < 0
            ? [node.parentNode, index(node._m) + side]
            : [node, runs[r + 2] + i - runs[r] + side];
      };
      // Caret geometry takes the box of the character after the point, so a soft wrap belongs to the next line.
      const rect = p => {
        const after =
            p < n && (text[p] !== '\n' || p === 0 || (text[p - 1] === '\n' && runs[run(p) + 1] >= 0)),
          i = after ? p : p - 1,
          r = run(i),
          node = runs[r + 1];
        if (i < 0 || node < 0) return null;
        if (runs[r + 2] >= 0) {
          const at = runs[r + 2] + i - runs[r] + !after,
            box =
              (after && textCall('dom.textRect', node, at, at + 1)[0]) ||
              textCall('dom.textRect', node, at, at)[0];
          return box && { x: box[0], y: box[1], h: box[3] };
        }
        const box = wrap(node).getBoundingClientRect();
        return { x: after ? box.left : box.right, y: box.top, h: box.height };
      };
      // The first index in [lo, hi) where test holds, for tests that hold from some index on.
      const search = (lo, hi, test) => {
        while (lo < hi) {
          const mid = (lo + hi) >> 1;
          if (test(mid)) hi = mid;
          else lo = mid + 1;
        }
        return lo;
      };
      // The first and last index on the line of p.
      const lineStart = p => {
        const box = rect(p);
        return box ? search(0, p, i => !(rect(i)?.y < box.y - box.h / 2)) : p;
      };
      const lineEnd = p => {
        const box = rect(p);
        return box ? search(p + 1, n + 1, i => !(rect(i)?.y < box.y + box.h / 2)) - 1 : p;
      };
      const vertical = (p, x) => {
        let start, end;
        if (forward) {
          start = lineEnd(p) + 1;
          if (start > n) return n;
          end = lineEnd(start);
        } else {
          end = lineStart(p) - 1;
          if (end < 0) return 0;
          start = lineStart(end);
        }
        const at = search(start, end + 1, i => !(rect(i)?.x < x));
        return at > start && (at > end || x - (rect(at - 1)?.x ?? -Infinity) <= rect(at).x - x) ? at - 1 : at;
      };
      const segment = (kind, i) =>
        (kind === 'word'
          ? (words ??= new Intl.Segmenter(undefined, { granularity: 'word' }))
          : kind === 'sentence'
            ? (sentences ??= new Intl.Segmenter(undefined, { granularity: 'sentence' }))
            : (graphemes ??= new Intl.Segmenter(undefined, { granularity: 'grapheme' }))
        )
          .segment(text)
          .containing(i);
      let p = from,
        x = this._x;
      if (granularity === 'character')
        p = forward
          ? p < n
            ? (s => s.index + s.segment.length)(segment('grapheme', p))
            : p
          : p > 0
            ? segment('grapheme', p - 1).index
            : p;
      else if (granularity === 'word') {
        // Like Chrome on macOS: to the far edge of the next word or punctuation, and line breaks count as words.
        const space = s => /^[^\S\n]+$/.test(s.segment);
        if (forward) {
          for (
            let s = p < n && segment('word', p);
            s;
            s = s.index + s.segment.length < n && segment('word', s.index + s.segment.length)
          )
            if (!space(s)) {
              p = s.index + s.segment.length;
              break;
            }
        } else
          for (let s = p > 0 && segment('word', p - 1); s; s = s.index > 0 && segment('word', s.index - 1))
            if (!space(s)) {
              p = s.index;
              break;
            }
      } else if (granularity === 'sentence' || granularity === 'sentenceboundary') {
        if (forward) {
          for (let at = p; at < n;) {
            const s = segment('sentence', at),
              end = s.index + s.segment.length;
            at = end;
            if (end - (text[end - 1] === '\n') > p) {
              p = end - (text[end - 1] === '\n');
              break;
            }
            if (granularity === 'sentenceboundary') break;
          }
        } else if (p > 0) p = segment('sentence', granularity === 'sentence' || p === n ? p - 1 : p).index;
      } else if (granularity === 'paragraphboundary')
        p = forward ? (text.indexOf('\n', p) + 1 || n + 1) - 1 : text.lastIndexOf('\n', p - 1) + 1;
      // As in Chrome, the ends of a page that starts or ends in editable content are no places for the caret.
      else if (granularity === 'documentboundary') {
        if (hidden[+forward]) return;
        p = forward ? n : 0;
      }
      // As in Chrome, editable text ends a line after the space at a soft wrap.
      else if (granularity === 'lineboundary')
        p = !forward
          ? lineStart(p)
          : (end => (end >= n || text[end] === '\n' || (!host && /[ \t]/.test(text[end])) ? end : end + 1))(
              lineEnd(p)
            );
      else {
        x ??= rect(p)?.x ?? 0;
        const start = text.lastIndexOf('\n', p - 1),
          end = text.indexOf('\n', p);
        do {
          const next = vertical(p, x);
          if (next === p) break;
          p = next;
        } while (granularity === 'paragraph' && p > start && (end < 0 || p <= end));
      }
      if ((p === 0 && !first) || (p === n && !last)) continue;
      const place = i =>
        (i > 0 && text[i - 1] !== '\n' && point(i - 1, 1)) ||
        (i < n && point(i, 0)) ||
        (i > 0 && point(i - 1, 1)) || [root, 0];
      return [...place(p), /line|paragraph$/.test(granularity) ? x : undefined];
    }
  }
  toString() {
    return call(
      'dom.selectionText',
      0,
      this.ranges.flatMap(range => rangeNodes(range).map(({ node, start, end }) => [node._id, start, end]))
    );
  }
}
