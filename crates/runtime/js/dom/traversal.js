const filterNode = (walker, node) =>
  !(walker.whatToShow & (1 << (node.nodeType - 1)))
    ? 3
    : walker.filter == null
      ? 1
      : +(typeof walker.filter === 'function' ? walker.filter(node) : walker.filter.acceptNode(node));
class TreeWalker {
  constructor(root, whatToShow = 0xffffffff, filter = null) {
    Object.assign(this, { root, whatToShow: whatToShow >>> 0, filter, currentNode: root });
  }
  parentNode() {
    for (let node = this.currentNode; node && node !== this.root;) {
      node = node.parentNode;
      if (node && filterNode(this, node) === 1) return (this.currentNode = node);
    }
    return null;
  }
  firstChild() {
    return this._children(true);
  }
  lastChild() {
    return this._children(false);
  }
  nextSibling() {
    return this._siblings(true);
  }
  previousSibling() {
    return this._siblings(false);
  }
  _children(first) {
    let node = first ? this.currentNode.firstChild : this.currentNode.lastChild;
    while (node) {
      const result = filterNode(this, node);
      if (result === 1) return (this.currentNode = node);
      const child = result === 3 && (first ? node.firstChild : node.lastChild);
      if (child) {
        node = child;
        continue;
      }
      for (;;) {
        const sibling = first ? node.nextSibling : node.previousSibling;
        if (sibling) {
          node = sibling;
          break;
        }
        node = node.parentNode;
        if (!node || node === this.root || node === this.currentNode) return null;
      }
    }
    return null;
  }
  _siblings(next) {
    let node = this.currentNode;
    if (node === this.root) return null;
    for (;;) {
      let sibling = next ? node.nextSibling : node.previousSibling;
      while (sibling) {
        node = sibling;
        const result = filterNode(this, node);
        if (result === 1) return (this.currentNode = node);
        sibling = next ? node.firstChild : node.lastChild;
        if (result === 2 || !sibling) sibling = next ? node.nextSibling : node.previousSibling;
      }
      node = node.parentNode;
      if (!node || node === this.root || filterNode(this, node) === 1) return null;
    }
  }
  previousNode() {
    for (let node = this.currentNode; node !== this.root;) {
      for (let sibling = node.previousSibling; sibling; sibling = node.previousSibling) {
        node = sibling;
        let result = filterNode(this, node);
        for (let child; result !== 2 && (child = node.lastChild);) {
          node = child;
          result = filterNode(this, node);
        }
        if (result === 1) return (this.currentNode = node);
      }
      if (node === this.root || !node.parentNode) return null;
      node = node.parentNode;
      if (filterNode(this, node) === 1) return (this.currentNode = node);
    }
    return null;
  }
  nextNode() {
    for (let node = this.currentNode, result = 1; ;) {
      for (let child; result !== 2 && (child = node.firstChild);) {
        node = child;
        result = filterNode(this, node);
        if (result === 1) return (this.currentNode = node);
      }
      let sibling = null;
      for (let up = node; up && up !== this.root && !(sibling = up.nextSibling); up = up.parentNode);
      if (!sibling) return null;
      node = sibling;
      result = filterNode(this, node);
      if (result === 1) return (this.currentNode = node);
    }
  }
}
// Pre-removal steps for `node`, or with `clear` for all its children.
const iteratorsRemove = (node, clear = false) => {
  for (const ref of iterators) {
    const it = ref.deref();
    if (!it) {
      iterators.delete(ref);
      continue;
    }
    const reference = it.referenceNode;
    if (
      !it.root.contains(node) ||
      (!clear && node === it.root) ||
      !node.contains(reference) ||
      (clear && reference === node)
    )
      continue;
    if (it.pointerBeforeReferenceNode) {
      let next = null;
      for (let up = node; up && up !== it.root && !(next = up.nextSibling); up = up.parentNode);
      if (next) {
        it.referenceNode = next;
        continue;
      }
      it.pointerBeforeReferenceNode = false;
    }
    let previous = clear ? null : node.previousSibling;
    if (previous) {
      while (previous.lastChild) previous = previous.lastChild;
      it.referenceNode = previous;
    } else it.referenceNode = clear ? node : node.parentNode;
  }
};
class NodeIterator {
  constructor(root, whatToShow = 0xffffffff, filter = null) {
    Object.assign(this, {
      root,
      whatToShow: whatToShow >>> 0,
      filter,
      referenceNode: root,
      pointerBeforeReferenceNode: true
    });
    iterators.add(new WeakRef(this));
  }
  nextNode() {
    return this._traverse(true);
  }
  previousNode() {
    return this._traverse(false);
  }
  detach() {}
  _traverse(next) {
    let node = this.referenceNode,
      before = this.pointerBeforeReferenceNode;
    for (;;) {
      if (next === before) before = !before;
      else if (next) {
        let following = node.firstChild;
        for (let up = node; !following && up && up !== this.root; up = up.parentNode)
          following = up.nextSibling;
        if (!following) return null;
        node = following;
      } else {
        if (node === this.root) return null;
        let previous = node.previousSibling;
        if (previous) {
          for (let child; (child = previous.lastChild);) previous = child;
          node = previous;
        } else node = node.parentNode;
      }
      if (filterNode(this, node) === 1) break;
    }
    this.referenceNode = node;
    this.pointerBeforeReferenceNode = before;
    return node;
  }
}
