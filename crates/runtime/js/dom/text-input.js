internal.__appsInput = (
  text,
  start,
  end,
  mark = false,
  selected = null,
  inputType,
  dataTransfer = null,
  explicit = null
) => {
  const target = active;
  if (!target || disabled(target) || target.readOnly) return finishComposition();
  // Plain edits of editable content take the selection, since the text of the host walks all of it.
  const lazy =
    start == null &&
    end == null &&
    composition === null &&
    !mark &&
    target.isContentEditable &&
    !editable(target) &&
    !terminalOf(target) &&
    selection.rangeCount > 0;
  const state = lazy ? { text: '', start: 0, end: 0 } : internal.__appsEditing();
  if (!state) return finishComposition();
  text = String(text);
  // A terminal shows the text that an input method composes at its cursor, and sends the result to its program.
  const session = terminalOf(target);
  if (session) {
    const began = composition !== null;
    if (mark && !began)
      dispatch(
        target,
        trusted(new CompositionEvent('compositionstart', { bubbles: true, composed: true, data: '' }))
      );
    if (mark)
      dispatch(
        target,
        trusted(new CompositionEvent('compositionupdate', { bubbles: true, composed: true, data: text }))
      );
    composition = mark ? { start: 0, end: text.length, at: 0, removed: '', text } : null;
    call('terminal.preedit', session, (target._preedit = mark ? text : ''));
    if (!mark && text) call('terminal.write', session, 0, text);
    if (!mark && began)
      dispatch(
        target,
        trusted(new CompositionEvent('compositionend', { bubbles: true, composed: true, data: text }))
      );
    return true;
  }
  start ??= composition?.start ?? Math.min(state.start, state.end);
  end ??= composition?.end ?? Math.max(state.start, state.end);
  start = Math.max(0, Math.min(start, state.text.length));
  end = Math.max(start, Math.min(end, state.text.length));
  const isComposing = mark || composition !== null,
    continuing = composition !== null,
    control = editable(target);
  inputType ??= isComposing ? 'insertCompositionText' : text ? 'insertText' : 'deleteContentBackward';
  if (mark && !composition) {
    composition = { start, end, at: start, removed: state.text.slice(start, end), text: '' };
    dispatch(
      target,
      trusted(new CompositionEvent('compositionstart', { bubbles: true, composed: true, data: '' }))
    );
  }
  if (isComposing)
    dispatch(
      target,
      trusted(new CompositionEvent('compositionupdate', { bubbles: true, composed: true, data: text }))
    );
  // Offsets at block boundaries are ambiguous. Reuse a matching selection, or locate the first replaced
  // character.
  const replaced = () => {
    if (explicit) return explicit.cloneRange();
    if (lazy) return selection.getRangeAt(0).cloneRange();
    if (
      selection.rangeCount &&
      start === Math.min(state.start, state.end) &&
      end === Math.max(state.start, state.end) &&
      target.contains(selection.getRangeAt(0).startContainer)
    )
      return selection.getRangeAt(0).cloneRange();
    const range = document.createRange(),
      [node, at] = textPoint(target, start + (start < end));
    range.setStart(node, at - (start < end));
    range.setEnd(...textPoint(target, end));
    return range;
  };
  const targetRanges = control ? [] : [new StaticRange(replaced())];
  const data =
    inputType.startsWith('delete') ||
    ['insertParagraph', 'insertLineBreak', 'historyUndo', 'historyRedo'].includes(inputType) ||
    (inputType === 'insertFromPaste' && !control)
      ? null
      : text;
  const options = {
    bubbles: true,
    composed: true,
    data,
    inputType,
    isComposing,
    dataTransfer: control ? null : dataTransfer
  };
  if (
    !dispatch(
      target,
      trusted(new InputEvent('beforeinput', { ...options, cancelable: !isComposing, targetRanges }))
    )
  )
    return;
  if (active !== target || !target.isConnected) return finishComposition();
  // Like Chrome, a delete with nothing to delete fires no `input`.
  if ((explicit || lazy ? replaced().collapsed : start === end) && inputType.startsWith('delete'))
    return true;
  if (control) {
    edited(target);
    setValue(target, state.text.slice(0, start) + text + state.text.slice(end));
    target.setSelectionRange(
      start + (selected?.[0] ?? text.length),
      start + (selected?.[1] ?? text.length),
      target._direction,
      true
    );
  } else {
    const range = replaced(),
      plain = target.getAttribute('contenteditable')?.toLowerCase() === 'plaintext-only';
    begin(
      target,
      range,
      !isComposing && inputType === 'insertText' && !!text && range.collapsed,
      /Backward$/.test(inputType),
      continuing
    );
    try {
      let style = typing;
      if (!range.collapsed) {
        const block = node => {
          let up = node.nodeType === 3 ? node.parentNode : node;
          while (up !== target && getComputedStyle(up).display.startsWith('inline')) up = up.parentNode;
          return up;
        };
        const first = block(range.startContainer),
          last = block(range.endContainer);
        // Text that the range only touches at its edge stays as it is, so observers see no change of it.
        const origin = [range.startContainer, range.startOffset],
          whole = range.startContainer;
        if (
          whole === range.endContainer &&
          whole.nodeType === 3 &&
          !range.startOffset &&
          range.endOffset === whole.length
        )
          range.selectNode(whole);
        if (range.startContainer.nodeType === 3 && range.startOffset === range.startContainer.length)
          range.setStartAfter(range.startContainer);
        if (range.endContainer.nodeType === 3 && !range.endOffset) range.setEndBefore(range.endContainer);
        const { startContainer: start, startOffset: offset } = range;
        style = formats(rangeNodes(range).find(part => part.end > part.start)?.node);
        range.deleteContents();
        // Like Chrome, a delete across blocks joins what is left of the last block to the first, after the inline
        // boxes that end at the join.
        if (last !== first && !last.contains(first) && last.isConnected && start.isConnected) {
          // Like Chrome, the <br> that ends the last block stays behind.
          if (last.lastChild?.localName === 'br') last.lastChild.remove();
          const moved = last._m.kids.map(of);
          let gone = last;
          while (
            gone.parentNode !== target &&
            !gone.parentNode.contains(first) &&
            gone.parentNode._m.kids
              .map(of)
              .every(node => node === gone || (node.nodeType === 3 && !/[^ \t\n\r]/.test(node.data)))
          )
            gone = gone.parentNode;
          let after = start.nodeType === 3 ? start : of(start._m.kids[offset - 1]);
          while (after && !after.nextSibling && after.parentNode !== first && after.parentNode !== target)
            after = after.parentNode;
          // Warning: move the nodes before the block goes, so that undo records the move.
          if (after) after.after(...moved);
          else start.prepend(...moved);
          gone.remove();
          const next = after?.nextSibling;
          if (after?.nodeType === 3 && next?.nodeType === 3) {
            after.appendData(next.data);
            next.remove();
          }
          range.setStart(start, offset);
          range.collapse(true);
        }
        if (origin[0].isConnected && origin[1] <= origin[0].length) {
          range.setStart(...origin);
          range.collapse(true);
        }
        // Text and inline elements that the delete emptied go, and the caret moves into the text beside them.
        let node = range.startContainer,
          at = range.startOffset;
        while (node !== target && (node.nodeType === 3 ? !node.length : emptyInline(node))) {
          at = index(node._m);
          const parent = node.parentNode;
          node.remove();
          node = parent;
        }
        for (
          let next = node.nodeType === 1 ? of(node._m.kids[at]) : node.nextSibling;
          next && (emptyInline(next) || (next.nodeType === 3 && !next.length));
        ) {
          const gone = next;
          next = next.nextSibling;
          gone.remove();
        }
        // Like Chrome, a block that the delete emptied keeps a <br> for its line.
        if (node !== target && node.nodeType === 1 && blockTag.test(node.localName) && !node.firstChild)
          node.append(document.createElement('br'));
        let before = node.nodeType === 1 && of(node._m.kids[at - 1]),
          after = node.nodeType === 1 && of(node._m.kids[at]);
        while (before?.nodeType === 1 && !blockTag.test(before.localName) && before.lastChild)
          before = before.lastChild;
        while (after?.nodeType === 1 && !blockTag.test(after.localName) && after.firstChild)
          after = after.firstChild;
        if (before?.nodeType === 3) [node, at] = [before, before.length];
        else if (after?.nodeType === 3) [node, at] = [after, 0];
        range.setStart(node, at);
        range.collapse(true);
      }
      if (inputType === 'insertParagraph' && !plain) {
        const { startContainer: before, startOffset: at } = range,
          inside = before.nodeType === 3 && at > 0 && at < before.length;
        const line = paragraph(target, range);
        if (before.nodeType === 3 && before.isConnected) rebalance(before, at, false, true);
        let first = line;
        while (first.firstChild && first.firstChild.localName !== 'br') first = first.firstChild;
        // Like Chrome, spaces that a split moves to the start of the new line become one no-break space, but a
        // text of only spaces keeps them after it. Spaces that a split leaves at the start of a text don't show,
        // so the caret goes after them.
        const lead = first.nodeType === 3 ? /^[ \t\n]*/.exec(first.data)[0].length : 0;
        if (inside && lead) first.replaceData(0, lead === first.length ? 0 : lead, ' ');
        selection.collapse(first, inside ? 0 : lead);
      } else if (inputType === 'insertLineBreak' && !plain) {
        const br = document.createElement('br');
        range.insertNode(br);
        if (
          !br.nextSibling ||
          (br.nextSibling.nodeType === 3 && !br.nextSibling.data && !br.nextSibling.nextSibling)
        )
          br.after(document.createElement('br'));
        selection.collapse(br.parentNode, index(br._m) + 1);
        style = [];
      } else {
        let [node, at] = text ? insertText(range, text) : [range.startContainer, range.startOffset];
        if (node.nodeType === 3 && !plain && !mark) {
          const white = c => c === ' ' || c === ' ';
          // Like Chrome, a delete at the end of a text node rebalances the spaces that start the next text on the line.
          let next = node;
          while (next !== target && !next.nextSibling) next = next.parentNode;
          for (next = next !== target && at === node.length && !text && next.nextSibling; next?.firstChild;)
            next = next.firstChild;
          const inline = (from, to) => {
            for (let up = from.parentNode; !up.contains(to); up = up.parentNode)
              if (!getComputedStyle(up).display.startsWith('inline')) return false;
            return true;
          };
          if (next?.nodeType === 3 && inline(next, node) && inline(node, next))
            rebalance(next, 0, false, true);
          else at = rebalance(node, at, white(text[0]), !text);
          if (text) rebalance(node, at + text.length, white(text.at(-1)), false);
        }
        // The typing style wraps the new text in the formatting that is not around it yet.
        const names =
            text && !isComposing && node.nodeType === 3 && new Set(formats(node).map(copy => copy.localName)),
          wrap = names ? style.filter(copy => !names.has(copy.localName)) : [];
        if (wrap.length) {
          const copy = element => {
              const node = element.cloneNode(false);
              node.removeAttribute('id');
              return node;
            },
            wrapper = copy(wrap[0]);
          let inner = wrapper;
          for (const element of wrap.slice(1)) inner = inner.appendChild(copy(element));
          const middle = at ? node.splitText(at) : node;
          if (middle.length > text.length) middle.splitText(text.length);
          middle.before(wrapper);
          inner.append(middle);
          node = middle;
          at = 0;
        }
        if (node.nodeType === 3)
          selection.setBaseAndExtent(
            node,
            at + (selected?.[0] ?? text.length),
            node,
            at + (selected?.[1] ?? text.length)
          );
        else selection.collapse(node, at);
        if (text) style = [];
      }
      typing = style;
    } finally {
      if (mark) pause();
      else finish();
    }
  }
  if (!mark && control && !inputType.startsWith('history')) {
    const [at, removed] = !isComposing
      ? [start, state.text.slice(start, end)]
      : composition
        ? [composition.at, composition.removed]
        : [start, ''];
    remember(
      target,
      at,
      removed,
      control || !/^insert(Paragraph|LineBreak)$/.test(inputType) ? text : '',
      !removed && /^insert(Text|CompositionText)$/.test(inputType)
    );
  }
  if (isComposing)
    composition = {
      start,
      end: start + text.length,
      at: composition?.at ?? start,
      removed: composition?.removed ?? '',
      text
    };
  dispatch(target, trusted(new InputEvent('input', options)));
  if (isComposing && !mark) {
    composition = null;
    dispatch(
      target,
      trusted(new CompositionEvent('compositionend', { bubbles: true, composed: true, data: text }))
    );
  }
  return true;
};
// Entries hold offsets into the text, so a change that bypassed the history clears it.
const undo = redo => {
  const host = active,
    history = host && histories.get(host),
    entry = history?.[redo ? 'redo' : 'undo'].pop(),
    inputType = redo ? 'historyRedo' : 'historyUndo';
  if (entry?.ops) {
    if (
      !dispatch(
        host,
        trusted(
          new InputEvent('beforeinput', {
            bubbles: true,
            cancelable: true,
            composed: true,
            inputType,
            data: null
          })
        )
      )
    ) {
      history[redo ? 'redo' : 'undo'].push(entry);
      return false;
    }
    try {
      replay(entry.ops, redo);
    } catch {
      history.undo.length = history.redo.length = history.size = 0;
      return false;
    }
    const [anchor, at, focus, to] = redo ? entry.after : entry.sel;
    try {
      selection.setBaseAndExtent(anchor, at, focus, to);
    } catch {
      selection.collapse(host, 0);
    }
    entry.typed = false;
    history[redo ? 'undo' : 'redo'].push(entry);
    dispatch(
      host,
      trusted(new InputEvent('input', { bubbles: true, composed: true, inputType, data: null }))
    );
    return true;
  }
  const state = internal.__appsEditing();
  if (!entry || !state) return false;
  const [from, to] = redo ? [entry.removed, entry.inserted] : [entry.inserted, entry.removed];
  if (state.text.slice(entry.at, entry.at + from.length) !== from) {
    history.undo.length = history.redo.length = 0;
    return false;
  }
  const done = !!internal.__appsInput(
    to,
    entry.at,
    entry.at + from.length,
    false,
    null,
    redo ? 'historyRedo' : 'historyUndo'
  );
  entry.typed = false;
  history[done !== redo ? 'redo' : 'undo'].push(entry);
  return done;
};
// The editing state without the text of editable content, which costs a walk of the whole host.
const editingState = () =>
  active?.isContentEditable && !editable(active) && !terminalOf(active)
    ? { text: '', start: 0, end: selection.rangeCount && !selection.isCollapsed ? 1 : 0, rich: true }
    : internal.__appsEditing();
const edit = (command, text = '') => {
  const target = active,
    state = editingState();
  if (command === 'undo' || command === 'redo') return undo(command === 'redo');
  if (command === 'selectAll') {
    if (editable(target)) target.select();
    else if (target?.isContentEditable) {
      selection.collapse(target, 0);
      selection.modify('move', 'backward', 'documentboundary');
      selection.modify('extend', 'forward', 'documentboundary');
    } else if (state) selection.selectAllChildren(target);
    else {
      const root = selection.anchorNode?.getRootNode();
      selection.selectAllChildren(root?.host ? root : document.body);
    }
    return true;
  }
  if (command === 'unselect') {
    if (editable(target)) target.setSelectionRange(target._end ?? 0, target._end ?? 0, 'none', true);
    else selection.removeAllRanges();
    return true;
  }
  if (!state) return false;
  const forward = command === 'forwardDelete',
    [start, end] = state.rich ? [] : [Math.min(state.start, state.end), Math.max(state.start, state.end)];
  if (command === 'insertText' || command === 'replace')
    return !!internal.__appsInput(
      text,
      start,
      end,
      false,
      null,
      command === 'replace' ? 'insertReplacementText' : 'insertText'
    );
  if (command === 'insertParagraph' || command === 'insertLineBreak')
    return active.localName !== 'input' && !!internal.__appsInput('\n', start, end, false, null, command);
  return remove(state, forward, 'character');
};
// Deletes the selection, or else what the same move with Shift would select. In editable content that is a
// move by the layout, so it joins blocks like Chrome.
const remove = (state, forward, unit) => {
  const text = state.text,
    start = Math.min(state.start, state.end),
    end = Math.max(state.start, state.end),
    line = unit === 'lineboundary';
  const type =
    'delete' +
    (line ? 'SoftLine' : unit === 'word' ? 'Word' : 'Content') +
    (forward ? 'Forward' : 'Backward');
  if (state.rich) {
    if (!selection.rangeCount) return false;
    let range = selection.getRangeAt(0).cloneRange();
    const point = range.collapsed && selection._point('extend', forward ? 'forward' : 'backward', unit),
      caret = [selection.focusNode, selection.focusOffset];
    if (point) {
      range = document.createRange();
      range.setStart(...(forward ? caret : point.slice(0, 2)));
      range.setEnd(...(forward ? point.slice(0, 2) : caret));
    }
    return !!internal.__appsInput('', null, null, false, null, type, null, range);
  }
  let from = start,
    to = end;
  if (start === end && forward)
    to = line
      ? (text.indexOf('\n', end) + 1 || text.length + 1) - 1
      : textBoundary(text, end, true, unit === 'word');
  else if (start === end)
    from = line ? text.lastIndexOf('\n', start - 1) + 1 : textBoundary(text, start, false, unit === 'word');
  return !!internal.__appsInput('', from, to, false, null, type);
};

internal.__appsEdit = (command, text = '') =>
  command === 'copy' || command === 'cut'
    ? internal.__appsClipboard(command)
    : void (command === 'paste' || command === 'pasteAndMatchStyle'
        ? internal.__appsClipboard('paste', text)
        : edit(command, text));
const editCommands = new Map(
  [
    'copy',
    'cut',
    'paste',
    'selectAll',
    'insertText',
    'insertParagraph',
    'insertLineBreak',
    'delete',
    'forwardDelete',
    'undo',
    'redo'
  ].map(name => [name.toLowerCase(), name])
);
// Like browsers, page scripts reach the clipboard only while they handle user input.
const enabled = command => {
  const state = editingState(),
    ranged = state ? state.start !== state.end : !selection.isCollapsed,
    writable = !!state && !active.readOnly && !disabled(active);
  return (
    (command === 'selectAll' ||
      (command === 'undo' || command === 'redo'
        ? !!histories.get(active)?.[command].length
        : command === 'copy'
          ? ranged
          : writable && (command !== 'cut' || ranged))) &&
    (!/^(copy|cut|paste)$/.test(command) || native > 0)
  );
};
const openWindow = (globalThis.open = (
  url = '',
  target = '',
  features = '',
  disposition = features ? 'new-window' : 'foreground-tab'
) => {
  [url, target, features] = [url, target, features].map(String);
  try {
    url = url && new URL(url, document.baseURI).href;
  } catch {
    throw new DOMException(`Invalid URL '${url}'`, 'SyntaxError');
  }
  if (/^_(self|top|parent)$/i.test(target)) {
    if (url) location.assign(url);
    return globalThis;
  }
  const id = call('dom.open', 'open', url, target, features, disposition);
  return id === null
    ? null
    : Object.freeze({
        get closed() {
          return call('dom.open', 'closed', id);
        },
        close() {
          call('dom.open', 'close', id);
        }
      });
});
Object.assign(Document.prototype, {
  execCommand(name, _ui, value) {
    const command = editCommands.get(String(name).toLowerCase());
    if (!command || !enabled(command)) return false;
    if (command === 'paste') internal.__appsClipboard('paste', call('dom.clipboard') ?? '');
    else if (command === 'copy' || command === 'cut') {
      const text = internal.__appsClipboard(command);
      if (text) call('dom.clipboard', text);
    } else edit(command, value === undefined ? '' : String(value));
    return true;
  },
  queryCommandSupported: name => editCommands.has(String(name).toLowerCase()),
  queryCommandEnabled(name) {
    const command = editCommands.get(String(name).toLowerCase());
    return !!command && enabled(command);
  }
});
internal.__appsNativeControl = (id, value, done) => {
  const target = wrap(id);
  if (!target || disabled(target)) return;
  if (value === null) return void fireClick(target, { detail: 1 }, true);
  if (target.type === 'range') value = rangeValue(target, value);
  if (value !== target.value) {
    edited(target);
    setValue(target, value);
    dispatch(target, trusted(new Event('input', { bubbles: true, composed: true })));
  }
  if (done) commit(target);
};
internal.__appsFrameEvent = (id, event) => {
  const target = wrap(id);
  if (event.type === 'did-finish-load') dispatch(target, new Event('load'));
  else if (event.type === 'did-fail-load') dispatch(target, new Event('error'));
  else if (event.type === 'message')
    dispatch(target, new MessageEvent('message', { data: event.data, origin: 'null' }));
};
