const nativeKeys = {
  backspace: 'Backspace',
  delete: 'Delete',
  enter: 'Enter',
  escape: 'Escape',
  tab: 'Tab',
  left: 'ArrowLeft',
  right: 'ArrowRight',
  up: 'ArrowUp',
  down: 'ArrowDown',
  home: 'Home',
  end: 'End',
  pageup: 'PageUp',
  pagedown: 'PageDown',
  insert: 'Insert',
  space: ' ',
  shift: 'Shift',
  control: 'Control',
  ctrl: 'Control',
  alt: 'Alt',
  command: 'Meta',
  super: 'Meta'
};
const keyCodes = {
  Backspace: 8,
  Tab: 9,
  Enter: 13,
  Shift: 16,
  Control: 17,
  Alt: 18,
  Escape: 27,
  ' ': 32,
  PageUp: 33,
  PageDown: 34,
  End: 35,
  Home: 36,
  ArrowLeft: 37,
  ArrowUp: 38,
  ArrowRight: 39,
  ArrowDown: 40,
  Insert: 45,
  Delete: 46,
  Meta: 91,
  Process: 229
};
let modifiers = {},
  graphemes,
  words,
  sentences;
const space = /\s/;
const textBoundary = (text, offset, forward, word = false) => {
  if (forward ? offset >= text.length : offset <= 0) return offset;
  if (word) {
    let at = offset;
    if (forward) {
      while (at < text.length && space.test(text[at])) at++;
      while (at < text.length && !space.test(text[at])) at++;
    } else {
      while (at > 0 && space.test(text[at - 1])) at--;
      while (at > 0 && !space.test(text[at - 1])) at--;
    }
    return at;
  }
  graphemes ??= new Intl.Segmenter(undefined, { granularity: 'grapheme' });
  const segment = graphemes.segment(text).containing(forward ? offset : offset - 1);
  return forward ? segment.index + segment.segment.length : segment.index;
};
const selectionExtent = (text, offset, granularity) => {
  if (granularity === 3) {
    const end = text.indexOf('\n', offset);
    return [offset ? text.lastIndexOf('\n', offset - 1) + 1 : 0, end < 0 ? text.length : end + 1];
  }
  words ??= new Intl.Segmenter(undefined, { granularity: 'word' });
  const word = words.segment(text).containing(Math.max(0, Math.min(offset, text.length - 1)));
  return word ? [word.index, word.index + word.segment.length] : [offset, offset];
};
const selectionRange = (node, offset, granularity, mode, boundary) => {
  const range = document.createRange();
  if (mode === 'all') range.selectNodeContents(wrap(boundary));
  else if (mode === 'none') range.selectNode(wrap(boundary));
  else if (granularity > 1) {
    let block = node.nodeType === 3 ? node.parentElement : node;
    while (
      block.parentElement &&
      (
        getComputedStyle(block).display ||
        (/^(span|a|b|strong|em|i|code|small)$/.test(block.localName) ? 'inline' : 'block')
      ).startsWith('inline')
    )
      block = block.parentElement;
    const [start, end] = selectionExtent(block.textContent, textOffset(block, node, offset), granularity);
    range.setStart(...textPoint(block, start));
    range.setEnd(...textPoint(block, end));
  } else {
    range.setStart(node, offset);
    range.collapse(true);
  }
  return range;
};
// As in Chrome, a label shares its hover and press with its control.
const labeled = list => {
  const label = list.find(node => node.localName === 'label'),
    control = label && labelControl(label);
  return control && !list.includes(control) ? [...list, control] : list;
};
// `between` runs after the pointer events, before the mouse events.
const hover = (target, data, between) => {
  if (target === hovered) return;
  const previous = hovered,
    from = previous ? path(previous) : [],
    to = target ? path(target) : [];
  hovered = target;
  call(
    'dom.hover',
    labeled(to).map(node => node._id)
  );
  for (const [kind, Type] of [
    ['pointer', PointerEvent],
    ['mouse', MouseEvent]
  ]) {
    const fire = (node, type, ancestors, relatedTarget, bubbles) => {
      const event = trusted(
        new Type(kind + type, {
          ...data,
          button: kind === 'pointer' ? -1 : 0,
          detail: 0,
          bubbles,
          cancelable: bubbles,
          composed: bubbles,
          relatedTarget
        })
      );
      eventState(event).which = 0;
      return dispatch(node, event, ancestors);
    };
    if (previous) fire(previous, 'out', from.slice(), target, true);
    from.forEach((node, index) => {
      if (node.nodeType !== 11 && !to.includes(node)) fire(node, 'leave', from.slice(index), target, false);
    });
    if (target) fire(target, 'over', to.slice(), previous, true);
    for (let index = to.length; index--;)
      if (to[index].nodeType !== 11 && !from.includes(to[index]))
        fire(to[index], 'enter', to.slice(index), previous, false);
    if (kind === 'pointer') between?.();
  }
};
let press = null,
  last = null,
  sliding = null,
  hoverCheck = null,
  scrollStart = null;
// As in Chrome, capture changes take effect before the next pointer event, and after `pointerup` ends the capture.
const settleCapture = data => {
  const pending = pointerCapture,
    current = gotCapture;
  if (pending === current) return;
  if (current) {
    gotCapture = null;
    dispatch(
      current,
      trusted(new PointerEvent('lostpointercapture', mouseInit(data, { cancelable: false })))
    );
  }
  if (pending) {
    gotCapture = pending;
    dispatch(pending, trusted(new PointerEvent('gotpointercapture', mouseInit(data, { cancelable: false }))));
  }
};
// As in Chrome, the hovered element follows DOM, layout and scroll changes under a still pointer, at most every 100 ms.
// A layout without DOM changes, like a transition, checks again until the layouts stop. During a press, a DOM change
// lets a pending pointer capture take effect.
let hoverLayout = 0;
const checkHover = () => {
  hoverCheck = null;
  if (!last || !hovered || (press && !pointerCapture)) return;
  const data = { clientX: last[0], clientY: last[1], buttons: press ? 1 : 0 },
    capture = pointerCapture,
    hit = capture ?? hitAt(last[0], last[1]);
  native++;
  try {
    if (!capture) settleCapture(data);
    hover(hit?.nodeType === 3 ? hit.parentElement : hit, mouseInit(data), () => settleCapture(data));
    settleCapture(data);
  } finally {
    native--;
  }
  hoverVersion = version;
  hoverLayout = moves[0];
};
const slide = (node, x) => {
  const rect = node.getBoundingClientRect(),
    thumb = Math.min(rect.height, 16),
    [min, max] = rangeBounds(node);
  setRange(
    node,
    min + Math.min(1, Math.max(0, (x - rect.left - thumb / 2) / (rect.width - thumb || 1))) * (max - min)
  );
};
const mouseInit = (data, extra) => ({
  bubbles: true,
  cancelable: true,
  composed: true,
  view: window,
  clientX: data.clientX,
  clientY: data.clientY,
  screenX: data.screenX ?? data.clientX,
  screenY: data.screenY ?? data.clientY,
  ctrlKey: !!data.ctrlKey,
  metaKey: !!data.metaKey,
  altKey: !!data.altKey,
  shiftKey: !!data.shiftKey,
  button: data.button ?? 0,
  buttons: data.buttons ?? 0,
  detail: data.detail ?? 0,
  movementX: last ? data.clientX - last[0] : 0,
  movementY: last ? data.clientY - last[1] : 0,
  pointerId: 1,
  pointerType: 'mouse',
  isPrimary: true,
  ...extra
});
// Queue the end event after finished-promise reactions, as browsers do.
internal.__appsDispatch = (name, ids, data = {}) => {
  if (
    transition?._phase === 'animate' &&
    /^(pointer|mouse|click|dblclick|auxclick|contextmenu|wheel|drag|drop)/.test(name)
  )
    ids = ids?.map(() => document.documentElement._id);
  else if (transitionNodes.size && ids?.some(id => transitionNodes.has(id))) {
    if (transitionNodes.has(ids[0]) && /^(animation|transition)/.test(name))
      data = { ...data, pseudoElement: transitionNodes.get(ids[0]) };
    ids = ids.map(id => (transitionNodes.has(id) ? document.documentElement._id : id));
  }
  const run = () => {
    native++;
    try {
      return nativeEvent(name, ids, data);
    } finally {
      native--;
    }
  };
  if (/^(animation|transition)(end|cancel)$/.test(name) && cssEvent(name, ids[0], data)) {
    microtask(run);
    return true;
  }
  return run();
};
const nativeEvent = (name, ids, data) => {
  if (name === 'pointerexit') {
    hover(null, data);
    last = null;
    return true;
  }
  if (name === 'fullscreen:exit') {
    if (fullscreens.length) exitFullscreen(true, true);
    return true;
  }
  if (name === 'window:focus' || name === 'window:blur') {
    const focused = name === 'window:focus',
      target = active;
    if (windowFocused === focused) return true;
    windowFocused = focused;
    if (!focused) finishComposition();
    if (target)
      call(
        'dom.focus',
        path(target).map(node => node._id),
        ring,
        !focused
      );
    if (data.quiet) return true;
    if (target && !focused) {
      commit(target);
      dispatch(target, trusted(new FocusEvent('blur', { view: window, composed: true })));
      if (active === target)
        dispatch(
          target,
          trusted(new FocusEvent('focusout', { view: window, bubbles: true, composed: true }))
        );
    }
    dispatch(globalThis, new Event(name.slice(7)));
    if (target && focused && active === target) {
      dispatch(target, trusted(new FocusEvent('focus', { view: window, composed: true })));
      if (active === target)
        dispatch(target, trusted(new FocusEvent('focusin', { view: window, bubbles: true, composed: true })));
    }
    return true;
  }
  if (name.startsWith('window:')) return dispatch(globalThis, new Event(name.slice(7)));
  if (/^(animation|transition)(start|end|run|cancel|iteration)$/.test(name)) {
    const target = wrap(ids[0]);
    return (
      !!target &&
      dispatch(
        target,
        trusted(
          new (name[0] === 'a' ? AnimationEvent : TransitionEvent)(name, {
            bubbles: true,
            composed: true,
            cancelable: name[0] === 't',
            ...data
          })
        )
      )
    );
  }
  if (name === 'modifiers') {
    const previous = modifiers;
    modifiers = data;
    for (const [field, key] of Object.entries({
      shiftKey: 'Shift',
      ctrlKey: 'Control',
      altKey: 'Alt',
      metaKey: 'Meta'
    })) {
      if (!!previous[field] !== !!data[field])
        nativeEvent(data[field] ? 'keydown' : 'keyup', [], {
          ...data,
          key,
          code: key + 'Left',
          location: 1,
          keyCode: keyCodes[key]
        });
    }
    return true;
  }
  if (name === 'keydown' || name === 'keyup') {
    if (name === 'keydown' && !hadKey && !data.metaKey && !data.ctrlKey && !data.altKey) {
      hadKey = true;
      if (active && !ring)
        call(
          'dom.focus',
          path(active).map(node => node._id),
          (ring = true),
          !windowFocused
        );
    }
    const target = active ?? document.body;
    if (!target) return false;
    if (data.nativeKey !== undefined) {
      const raw = data.nativeKey,
        upper = raw.toUpperCase(),
        named = nativeKeys[raw] ?? (/^f\d{1,2}$/.test(raw) ? upper : null);
      const code = /^[a-z]$/i.test(raw)
        ? 'Key' + upper
        : /^\d$/.test(raw)
          ? 'Digit' + raw
          : ({
              ' ': 'Space',
              space: 'Space',
              '-': 'Minus',
              '=': 'Equal',
              '[': 'BracketLeft',
              ']': 'BracketRight',
              '\\': 'Backslash',
              ';': 'Semicolon',
              "'": 'Quote',
              ',': 'Comma',
              '.': 'Period',
              '/': 'Slash',
              '`': 'Backquote'
            }[raw] ??
            named ??
            '');
      // Like Chrome, a key that the input method took has key code 229, and its key is `Process` except on macOS.
      const { ime, ...rest } = data,
        key =
          ime && !navigator.platform.includes('Mac')
            ? 'Process'
            : (named ?? data.keyChar ?? (data.shiftKey ? upper : raw));
      data = {
        ...rest,
        key,
        code,
        keyCode: ime
          ? 229
          : (keyCodes[key] ??
            (/^[a-z0-9]$/i.test(raw)
              ? upper.charCodeAt(0)
              : /^F\d+$/.test(code)
                ? 111 + Number(code.slice(1))
                : 0))
      };
    }
    if (name === 'keydown' && data.key === 'Escape' && fullscreens.length) {
      exitFullscreen(true);
      return false;
    }
    const event = trusted(
      new KeyboardEvent(name, {
        bubbles: true,
        cancelable: true,
        composed: true,
        isComposing: composition !== null,
        ...data
      })
    );
    if (!dispatch(target, event)) return false;
    if (event.isComposing || event.keyCode === 229) return true;
    // Like Chrome, keys that type a character, and Enter, fire `keypress`. Canceling it stops the text.
    if (
      name === 'keydown' &&
      !event.metaKey &&
      !event.ctrlKey &&
      (event.key === 'Enter' || [...event.key].length === 1)
    ) {
      const { key, code, location, repeat, shiftKey, altKey } = event,
        char = key === 'Enter' ? 13 : key.codePointAt(0);
      if (
        !dispatch(
          target,
          trusted(
            new KeyboardEvent('keypress', {
              bubbles: true,
              cancelable: true,
              composed: true,
              key,
              code,
              location,
              repeat,
              shiftKey,
              altKey,
              keyCode: char,
              charCode: char
            })
          )
        )
      )
        return false;
    }
    const plain = !event.metaKey && !event.ctrlKey && !event.altKey,
      tag = target.localName,
      type = tag === 'input' ? target.type : '';
    const session = data.nativeKey !== undefined && terminalOf(target);
    if (session) {
      const mac = navigator.platform.includes('Mac'),
        lower = event.key.toLowerCase(),
        down = name === 'keydown';
      // Copy and paste are Cmd+C and Cmd+V on macOS, and Ctrl+Shift+C and Ctrl+Shift+V elsewhere, because Ctrl+C is for the program.
      if (!mac && down && event.ctrlKey && event.shiftKey && (lower === 'c' || lower === 'v')) {
        if (lower === 'v') internal.__appsClipboard('paste', call('dom.clipboard') ?? '');
        else {
          const text = internal.__appsClipboard('copy');
          if (text) call('dom.clipboard', text);
        }
        return false;
      }
      if (mac && down && event.metaKey && !event.ctrlKey && !event.altKey && lower === 'a') {
        call('terminal.control', session, 4, 0);
        return false;
      }
      if (
        !(mac && event.metaKey) &&
        call(
          'terminal.key',
          session,
          down ? (event.repeat ? 2 : 1) : 0,
          data.nativeKey,
          data.keyChar ?? '',
          terminalMods(event) | (target.hasAttribute('option-as-alt') ? 16 : 0)
        )
      )
        return false;
      if (!down) return true;
    }
    if (name === 'keyup') {
      if (
        event.key === ' ' &&
        plain &&
        (tag === 'button' ||
          /^(button|submit|reset|image|checkbox)$/.test(type) ||
          (type === 'radio' && !target.checked) ||
          tag === 'summary') &&
        !disabled(target)
      )
        fireClick(target, { detail: 0 }, true);
      return true;
    }
    const state = editingState(),
      mac = navigator.platform.includes('Mac'),
      primary = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey,
      lower = event.key.toLowerCase();
    if (primary && !event.altKey && lower === 'a') {
      edit('selectAll');
      return false;
    }
    if (state) {
      const start = Math.min(state.start, state.end),
        end = Math.max(state.start, state.end);
      if (primary && !event.altKey && (lower === 'z' || (!mac && !event.shiftKey && lower === 'y'))) {
        edit(event.shiftKey || lower === 'y' ? 'redo' : 'undo');
        return false;
      }
      const backward =
        event.key === 'Backspace' ||
        (mac && event.ctrlKey && !event.metaKey && !event.altKey && event.key === 'h');
      const forward =
        event.key === 'Delete' ||
        (mac && event.ctrlKey && !event.metaKey && !event.altKey && event.key === 'd');
      if (backward || forward) {
        const word = mac
          ? event.altKey && !event.metaKey && !event.ctrlKey
          : event.ctrlKey && !event.altKey && !event.metaKey;
        const line = mac && event.metaKey && !event.ctrlKey && !event.altKey;
        if (word || line || (!event.altKey && !event.metaKey && (!event.ctrlKey || mac))) {
          remove(state, forward, line ? 'lineboundary' : word ? 'word' : 'character');
          return false;
        }
      }
      if (event.key === 'Enter' && plain && (tag === 'textarea' || target.isContentEditable)) {
        internal.__appsInput(
          '\n',
          state.rich ? null : start,
          state.rich ? null : end,
          false,
          null,
          tag === 'textarea' || event.shiftKey ? 'insertLineBreak' : 'insertParagraph'
        );
        return false;
      }
      if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) {
        const word = mac ? event.altKey : event.ctrlKey,
          documentEdge = mac ? event.metaKey : event.ctrlKey;
        const horizontal = ['ArrowLeft', 'ArrowRight'].includes(event.key),
          pos = state.end;
        // Like Chrome, left and right follow the direction of the block.
        const right =
          ['ArrowRight', 'ArrowDown', 'End'].includes(event.key) !==
          (horizontal && rtlBlock(editable(target) ? target : selection.focusNode));
        const unit =
          (documentEdge && !horizontal) || (mac && ['Home', 'End'].includes(event.key))
            ? 'documentboundary'
            : ['Home', 'End'].includes(event.key) || (mac && event.metaKey && horizontal)
              ? 'lineboundary'
              : horizontal
                ? word
                  ? 'word'
                  : 'character'
                : 'line';
        if (!editable(target)) {
          selection.modify(event.shiftKey ? 'extend' : 'move', right ? 'forward' : 'backward', unit);
          return false;
        }
        let next = pos;
        if (unit === 'documentboundary') next = right ? state.text.length : 0;
        else if (unit === 'lineboundary')
          next = right
            ? state.text.indexOf('\n', pos) < 0
              ? state.text.length
              : state.text.indexOf('\n', pos)
            : pos === 0
              ? 0
              : state.text.lastIndexOf('\n', pos - 1) + 1;
        else if (!event.shiftKey && start !== end && horizontal && !word) next = right ? end : start;
        else if (horizontal) next = textBoundary(state.text, pos, right, word);
        else {
          const lineStart = state.text.lastIndexOf('\n', pos - 1) + 1,
            column = pos - lineStart;
          const lineEnd = state.text.indexOf('\n', pos);
          if (right) {
            const nextEnd = state.text.indexOf('\n', lineEnd + 1);
            next =
              lineEnd < 0
                ? state.text.length
                : Math.min(lineEnd + 1 + column, nextEnd < 0 ? state.text.length : nextEnd);
          } else {
            const previousStart = state.text.lastIndexOf('\n', lineStart - 2) + 1;
            next = lineStart === 0 ? 0 : Math.min(previousStart + column, lineStart - 1);
          }
        }
        const anchor = event.shiftKey ? state.start : next;
        target.setSelectionRange(
          Math.min(anchor, next),
          Math.max(anchor, next),
          next < anchor ? 'backward' : next > anchor || !mac ? 'forward' : 'none',
          true
        );
        return false;
      }
    }
    if (event.key === 'Enter' && plain && tag === 'input') {
      if (editable(target))
        dispatch(
          target,
          trusted(
            new InputEvent('beforeinput', {
              bubbles: true,
              cancelable: true,
              composed: true,
              inputType: 'insertLineBreak',
              data: null
            })
          )
        );
      commit(target);
      const form = target.form;
      if (form && active === target) {
        const submit = controlsOf(form).find(control =>
          control.localName === 'button' ? control.type === 'submit' : /^(submit|image)$/.test(control.type)
        );
        if (submit) {
          if (!disabled(submit)) fireClick(submit, { detail: 0 }, true);
        } else if (
          [...form.elements].filter(control => editable(control) && control.localName === 'input').length ===
          1
        )
          submitForm(form, null);
      }
      return false;
    }
    if (
      event.key === 'Enter' &&
      plain &&
      (tag === 'button' ||
        /^(button|submit|reset|image)$/.test(type) ||
        ((tag === 'a' || tag === 'area') && target.hasAttribute('href')) ||
        tag === 'summary') &&
      !disabled(target)
    ) {
      fireClick(target, { detail: 0 }, true);
      return false;
    }
    if (event.key === 'Escape' && watchers.length) {
      const top = watchers.at(-1);
      if (top._popover) hidePopover(top, true, true);
      else if (top.closedBy !== 'none' && dispatch(top, trusted(new Event('cancel', { cancelable: true }))))
        top.close();
      return false;
    }
    if (tag === 'select' && plain && event.key === ' ') {
      openSelect(target);
      return false;
    }
    if (
      (tag === 'select' &&
        plain &&
        !disabled(target) &&
        /^(ArrowUp|ArrowDown|Home|End|PageUp|PageDown)$/.test(event.key)) ||
      (tag === 'select' && plain && event.key.length === 1 && event.key !== ' ')
    ) {
      const list = options(target).filter(option => !disabled(option)),
        index = list.findIndex(option => option._current);
      const next =
        event.key.length === 1
          ? (list.find(
              (option, i) => i > index && option.text.toLowerCase().startsWith(event.key.toLowerCase())
            ) ?? list.find(option => option.text.toLowerCase().startsWith(event.key.toLowerCase())))
          : list[
              event.key === 'Home' || event.key === 'PageUp'
                ? 0
                : event.key === 'End' || event.key === 'PageDown'
                  ? list.length - 1
                  : Math.max(0, Math.min(list.length - 1, index + (event.key === 'ArrowDown' ? 1 : -1)))
            ];
      if (next) pickOption(target, next);
      return false;
    }
    if (
      tag === 'input' &&
      type === 'range' &&
      plain &&
      !disabled(target) &&
      /^(Arrow(Up|Down|Left|Right)|Home|End|Page(Up|Down))$/.test(event.key)
    ) {
      const [min, max, step] = rangeBounds(target),
        unit = step || (max - min) / 100,
        key = event.key,
        before = target.value;
      setRange(
        target,
        key === 'Home'
          ? min
          : key === 'End'
            ? max
            : Number(before) +
              (/Up|Right/.test(key) ? 1 : -1) *
                (key.startsWith('Page') ? Math.max(unit, (max - min) / 10) : unit)
      );
      if (target.value !== before) {
        interacted(target);
        dispatch(target, trusted(new Event('change', { bubbles: true })));
      }
      return false;
    }
    if (type === 'radio' && plain && /^Arrow(Up|Down|Left|Right)$/.test(event.key)) {
      const list = group(target).filter(radio => radio === target || focusable(radio)),
        back =
          /Up|Left/.test(event.key) !==
          (/Left|Right/.test(event.key) && getComputedStyle(target).direction === 'rtl');
      const next = list[(list.indexOf(target) + (back ? -1 : 1) + list.length) % list.length];
      if (next !== target) {
        next.focus();
        fireClick(next, { detail: 0 }, true);
      }
      return false;
    }
    const sign =
      plain &&
      (!event.shiftKey || event.key === ' ') &&
      !editable(target) &&
      !target.isContentEditable &&
      tag !== 'select' &&
      !(event.key === ' ' && activation(target))
        ? {
            ' ': event.shiftKey ? -1 : 1,
            PageDown: 1,
            PageUp: -1,
            ArrowDown: 1,
            ArrowUp: -1,
            ArrowRight: 1,
            ArrowLeft: -1,
            Home: -1,
            End: 1
          }[event.key]
        : 0;
    if (sign) {
      // Like Chrome: the focused box, or else the box of the last press, or the nearest ancestor that can scroll that way. Then the page.
      const x = /Left|Right/.test(event.key),
        root = document.scrollingElement;
      let box = active ?? scrollStart;
      for (; box && box !== root && box.nodeType === 1; box = box.parentElement) {
        const style = getComputedStyle(box),
          at = x ? box.scrollLeft : box.scrollTop,
          range = x ? box.scrollWidth - box.clientWidth : box.scrollHeight - box.clientHeight;
        // A box that scrolls from its end has offsets from -range to 0.
        const flex = style.display.endsWith('flex'),
          low = (
            x
              ? (style.direction === 'rtl') !== (flex && style.flexDirection === 'row-reverse')
              : flex && style.flexDirection === 'column-reverse'
          )
            ? -range
            : 0;
        if (
          /auto|scroll/.test(x ? style.overflowX : style.overflowY) &&
          (sign > 0 ? at < low + range : at > low)
        )
          break;
      }
      if (!box?.isConnected || box.nodeType !== 1 || box === document.body) box = root;
      const size = x ? box.clientWidth : box.clientHeight,
        step = /Arrow/.test(event.key)
          ? 40
          : /Home|End/.test(event.key)
            ? x
              ? box.scrollWidth
              : box.scrollHeight
            : Math.max(size * 0.875, size - 20);
      box.scrollBy({ [x ? 'left' : 'top']: sign * step, behavior: 'smooth' });
      return false;
    }
    if (event.key === 'Tab' && !event.metaKey && !event.ctrlKey && !event.altKey) {
      // Wrap only records whose tabIndex can be 0 or more: wrappers live until their nodes leave the page.
      // Without a focused element, Tab starts at the last press or the place of the removed focused element: the
      // count of candidates before that place in the composed tree.
      const [at, before] = active ? [] : (navStart ?? []),
        end = {};
      laidOut();
      const found = [],
        stack = [records[0]],
        scrollers = new Set();
      let boundary = -1;
      while (stack.length) {
        const rec = stack.pop(),
          tag = rec.tag;
        if (rec === end) {
          boundary = found.length;
          continue;
        }
        if (rec === before?._m) boundary = found.length;
        if (
          tag[0] !== '#' &&
          (rec.attrs.has('tabindex') ||
            rec.attrs.has('contenteditable') ||
            tag.includes('-') ||
            /^(input|textarea|button|select|iframe|summary|terminal)$/.test(tag) ||
            ((tag === 'a' || tag === 'area') && rec.attrs.has('href')))
        ) {
          const node = of(rec);
          if (
            (/^\s*[+-]?\d/.test(rec.attrs.get('tabindex') ?? '') ? node.tabIndex >= 0 : tag !== 'dialog') &&
            focusable(node) &&
            !(node.isContentEditable && node.parentElement?.isContentEditable)
          )
            found.push(node);
        } else if (tag[0] !== '#' && overflows(rec.id)) {
          const node = of(rec);
          if (focusable(node)) {
            scrollers.add(node);
            found.push(node);
          }
        }
        const assigned =
            tag === 'slot' && of(rec) instanceof HTMLSlotElement
              ? call('dom.assignedNodes', rec.id, false)
              : null,
          kids = assigned?.length ? assigned.map(id => records[id]) : (rec.shadow ?? rec).kids;
        if (rec === at?._m) {
          if (before === undefined) boundary = found.length;
          else if (before === null) stack.push(end);
        }
        for (let index = kids.length; index--;) stack.push(kids[index]);
      }
      // Like Chrome, a scroller is a Tab stop only when nothing in it is one.
      const sorted = found
          .map((node, order) => [node.tabIndex > 0 ? node.tabIndex : Infinity, order, node])
          .filter(entry => !scrollers.has(entry[2]) || !entry[2].contains(found[entry[1] + 1] ?? null))
          .sort((a, b) => a[0] - b[0] || a[1] - b[1]),
        list = sorted.map(entry => entry[2]),
        index = list.indexOf(active);
      let next =
        index < 0
          ? event.shiftKey
            ? list.length - 1
            : 0
          : (index + (event.shiftKey ? -1 : 1) + list.length) % list.length;
      if (index < 0 && boundary >= 0) {
        const from = event.shiftKey
          ? sorted.findLastIndex(entry => entry[1] < boundary)
          : sorted.findIndex(entry => entry[1] >= boundary);
        if (from >= 0) next = from;
      }
      // Like Chrome, keyboard focus selects all the text of an input. A textarea keeps its selection.
      const node = list[next],
        all = node instanceof HTMLInputElement && editable(node) && node !== active;
      if (all) node.setSelectionRange(0, node.value.length, 'none', true);
      if (node && node !== active) mouseFocus = false;
      node?.focus();
      return false;
    }
    return true;
  }
  const located = Number.isFinite(data.clientX) && Number.isFinite(data.clientY);
  const hit = pointerCapture ?? wrap(ids[0]) ?? (located ? hitAt(data.clientX, data.clientY) : null),
    element = hit?.nodeType === 3 ? hit.parentElement : hit;
  if (!located)
    data = {
      ...data,
      clientX: Number.isFinite(data.clientX) ? data.clientX : (last?.[0] ?? 0),
      clientY: Number.isFinite(data.clientY) ? data.clientY : (last?.[1] ?? 0)
    };
  if (name === 'click') {
    if (element) {
      fireClick(element, mouseInit(data), true);
      if (data.detail === 2) dispatch(element, trusted(new MouseEvent('dblclick', mouseInit(data))));
    }
    return !!element;
  }
  if (name === 'wheel') {
    const target = element ?? document.body,
      result =
        !target ||
        dispatch(
          target,
          trusted(
            new WheelEvent(
              'wheel',
              mouseInit(data, {
                deltaX: data.deltaX ?? 0,
                deltaY: data.deltaY ?? 0,
                deltaMode: data.deltaMode ?? 0
              })
            )
          )
        );
    last = [data.clientX, data.clientY];
    return result;
  }
  if (name !== 'pointermove' && name !== 'pointerdown' && name !== 'pointerup') return false;
  if (name === 'pointerdown') finishComposition();
  // Like Chrome, a new capture target gets the pointer boundary events, then `gotpointercapture`, then the mouse ones.
  if (!pointerCapture) settleCapture(data);
  hover(element, mouseInit(data), () => settleCapture(data));
  hoverVersion = version;
  hoverLayout = moves[0];
  settleCapture(data);
  // A terminal gets the pointer while a button is down, also outside its box, and every move above it.
  if (terminalDrag && name !== 'pointerdown') {
    if (terminalOf(terminalDrag))
      terminalMouse(
        terminalOf(terminalDrag),
        name === 'pointerup' ? 1 : 2,
        name === 'pointerup' ? ([1, 3, 2][data.button ?? 0] ?? 0) : 0,
        data
      );
    if (name === 'pointerup' && !data.buttons) terminalDrag = null;
  } else if (name === 'pointermove' && terminalOf(element)) terminalMouse(terminalOf(element), 2, 0, data);
  const target = element ?? sliding?.[0] ?? (selectionDrag ? selectionDrag.host : null),
    button = data.button ?? 0,
    init = mouseInit(data, name === 'pointermove' ? { button: -1, detail: 0 } : { detail: 0 });
  last = [data.clientX, data.clientY];
  if (name === 'pointerdown' && target)
    call(
      'dom.active',
      labeled(path(target)).map(node => node._id)
    );
  if (name === 'pointerup' && !data.buttons) call('dom.active', []);
  if (!target) return false;
  const first = name === 'pointerdown' && (!press || press.button === button),
    ended = name === 'pointerup' && !data.buttons;
  if (first) {
    press = { target, button, detail: data.detail ?? 1, mouse: true };
  }
  if (first || ended) {
    if (autos.length || hints.length) {
      const clicked = nearestPopover(target, [...autos, ...hints]),
        invoker =
          path(target)
            .map(node => node.nodeType === 1 && invoked(node))
            .find(popover => popover?._popover && popover._popover !== 'manual') ?? null;
      const ancestor = position(clicked) > position(invoker) ? clicked : invoker;
      if (first) pressedPopover = ancestor;
      else {
        const same = ancestor === pressedPopover;
        pressedPopover = null;
        if (same) hideUntil(ancestor ?? document);
      }
    }
    if (dialogs.length) {
      let clicked = path(target).find(node => node.localName === 'dialog' && dialogs.includes(node)) ?? null;
      if (clicked === target && clicked._modal) {
        const box = clicked.getBoundingClientRect();
        if (
          data.clientX < box.left ||
          data.clientY < box.top ||
          data.clientX >= box.right ||
          data.clientY >= box.bottom
        )
          clicked = null;
      }
      if (first) pressedDialog = clicked;
      else {
        const same = clicked === pressedDialog,
          top = dialogs.at(-1);
        pressedDialog = null;
        if (same && top && top !== clicked && top.closedBy === 'any') top.requestClose();
      }
    }
  }
  const result = dispatch(
    target,
    trusted(new PointerEvent(first ? 'pointerdown' : ended ? 'pointerup' : 'pointermove', init))
  );
  if (first && !result) press.mouse = false;
  const blocked = path(target).some(
    node => node.nodeType === 1 && /^(button|input|select|textarea)$/.test(node.localName) && disabled(node)
  );
  const moved = name === 'pointermove',
    down = trusted(
      new MouseEvent(name === 'pointerdown' ? 'mousedown' : name === 'pointerup' ? 'mouseup' : 'mousemove', {
        ...init,
        button: moved ? 0 : button,
        detail: moved ? 0 : (press?.detail ?? data.detail ?? 1)
      })
    );
  if (moved) eventState(down).which = 0;
  // Disabled controls get no mouse events, but a press on them still moves the focus.
  const mouse = (press?.mouse ?? true) && (blocked || dispatch(target, down));
  // Like Chrome, every press sets the place where Tab starts.
  if (name === 'pointerdown') navStart = [target.nodeType === 1 ? target : target.parentElement];
  if (name === 'pointerdown' && mouse) {
    if (button === 0) selectionDrag = null;
    const focus = path(target).find(
      node => focusable(node, true) && !(node.isContentEditable && node.parentElement?.isContentEditable)
    );
    const offset =
      editable(focus) && button === 0 ? textCall('dom.textIndex', focus._id, data.clientX, data.clientY) : 0;
    // Like Chrome, a press that moves the focus forgets the last key, and one that focuses an element makes it a mouse focus.
    if (focus ? focus !== active : button === 0 && active) {
      hadKey = false;
      if (focus) mouseFocus = true;
    }
    if (focus) focus.focus({ preventScroll: true });
    else if (button === 0) active?.blur();
    scrollStart = target.nodeType === 1 ? target : target.parentElement;
    if (button === 0 && focus?.localName === 'select') openSelect(focus);
    if (terminalOf(focus)) {
      terminalDrag = focus;
      terminalMouse(terminalOf(focus), 0, [1, 3, 2][button] ?? 0, data);
    } else if (button === 0 && focus?.localName === 'input' && focus.type === 'range') {
      sliding = [focus, focus.value];
      slide(focus, data.clientX);
    } else if (button === 0 && editable(focus)) {
      const anchor = data.shiftKey ? (internal.__appsEditing()?.start ?? offset) : offset;
      const granularity = data.shiftKey ? 1 : Math.min(3, data.detail ?? 1);
      const [start, end] =
        granularity > 1 ? selectionExtent(focus.value, offset, granularity) : [anchor, offset];
      focus.setSelectionRange(
        Math.min(start, end),
        Math.max(start, end),
        end < start ? 'backward' : navigator.platform.includes('Mac') ? 'none' : 'forward',
        true
      );
      selectionDrag = {
        host: focus,
        offset: start,
        endOffset: end,
        granularity,
        x: data.clientX,
        y: data.clientY
      };
    } else if (button === 0 && !blocked && call('dom.userSelect', target._id)[0] !== 'none') {
      const host = focus?.isContentEditable ? focus : target.getRootNode();
      const point = document.caretRangeFromPoint(data.clientX, data.clientY);
      if (point && host.contains(point.startContainer)) {
        const [mode, boundary] = call('dom.userSelect', point.startContainer._id);
        if (
          mode !== 'none' &&
          dispatch(
            point.startContainer,
            trusted(new Event('selectstart', { bubbles: true, cancelable: true }))
          )
        ) {
          const granularity = data.shiftKey ? 1 : Math.min(3, data.detail ?? 1);
          const range = selectionRange(point.startContainer, point.startOffset, granularity, mode, boundary);
          if (data.shiftKey && host.contains(selection.anchorNode))
            selection.extend(range.endContainer, range.endOffset);
          else
            selection.setBaseAndExtent(
              range.startContainer,
              range.startOffset,
              range.endContainer,
              range.endOffset
            );
          selectionDrag = {
            host,
            node: selection.anchorNode,
            offset: selection.anchorOffset,
            endNode: selection.focusNode,
            endOffset: selection.focusOffset,
            granularity,
            x: data.clientX,
            y: data.clientY
          };
        }
      }
    }
  }
  if (sliding && name !== 'pointerdown') {
    slide(sliding[0], data.clientX);
    if (ended) {
      if (sliding[0].value !== sliding[1]) {
        interacted(sliding[0]);
        dispatch(sliding[0], trusted(new Event('change', { bubbles: true })));
      }
      sliding = null;
    }
  }
  if (
    name === 'pointerdown' &&
    !blocked &&
    (button === 2 || (button === 0 && data.ctrlKey && navigator.platform.includes('Mac'))) &&
    dispatch(target, trusted(new PointerEvent('contextmenu', { ...init, button: 2 })))
  ) {
    const element = target.nodeType === 1 ? target : target.parentElement,
      link = element?.closest?.('a[href]'),
      media = element?.closest?.('img,video,audio,canvas'),
      field = element?.closest?.('input,textarea,[contenteditable=""],[contenteditable="true"]'),
      selected = String(getSelection?.() ?? ''),
      kind = media?.localName;
    host('dom.contextMenu', {
      x: data.clientX,
      y: data.clientY,
      linkURL: link?.href ?? '',
      linkText: link?.textContent ?? '',
      pageURL: location.href,
      frameURL: location.href,
      srcURL: media?.currentSrc ?? media?.src ?? '',
      mediaType: kind === 'img' ? 'image' : (kind ?? 'none'),
      hasImageContents: kind === 'img',
      isEditable: !!field,
      selectionText: selected,
      titleText: element?.title ?? '',
      altText: media?.alt ?? '',
      misspelledWord: '',
      dictionarySuggestions: [],
      selectionRect: { x: 0, y: 0, width: 0, height: 0 },
      frameCharset: 'UTF-8',
      formControlType: field?.localName === 'input' ? field.type : 'none',
      spellcheckEnabled: false,
      menuSourceType: 'mouse',
      mediaFlags: {},
      editFlags: {
        canUndo: !!field,
        canRedo: !!field,
        canCut: !!field && !!selected,
        canCopy: !!selected,
        canPaste: !!field,
        canDelete: !!field && !!selected,
        canSelectAll: true,
        canEditRichly: false
      }
    });
  }
  if (
    ((name === 'pointermove' && result) || ended) &&
    selectionDrag &&
    (selectionDrag.x !== data.clientX || selectionDrag.y !== data.clientY)
  ) {
    const { host, node, offset, endNode, endOffset, granularity } = selectionDrag;
    selectionDrag.x = data.clientX;
    selectionDrag.y = data.clientY;
    if (editable(host)) {
      let end = textCall('dom.textIndex', host._id, data.clientX, data.clientY),
        start = offset;
      if (granularity > 1) {
        const extent = selectionExtent(host.value, end, granularity);
        [start, end] = end < offset ? [endOffset, extent[0]] : [offset, Math.max(endOffset, extent[1])];
      }
      host.setSelectionRange(
        Math.min(start, end),
        Math.max(start, end),
        end < start ? 'backward' : navigator.platform.includes('Mac') ? 'none' : 'forward',
        true
      );
    } else {
      const point = document.caretRangeFromPoint(data.clientX, data.clientY);
      if (point && host.contains(point.startContainer)) {
        const [mode, boundary] = call('dom.userSelect', point.startContainer._id);
        const range = selectionRange(point.startContainer, point.startOffset, granularity, mode, boundary);
        const backward = comparePoints(point.startContainer, point.startOffset, node, offset) < 0;
        const side = backward === (mode === 'none') ? 'end' : 'start';
        selection.setBaseAndExtent(
          backward ? endNode : node,
          backward ? endOffset : offset,
          range[side + 'Container'],
          range[side + 'Offset']
        );
      }
    }
  }
  // As in Chrome, the capture ends before `click`.
  if (ended) {
    pointerCapture = null;
    settleCapture(data);
  }
  if (name === 'pointerup' && press?.button === button) {
    const down = path(press.target),
      common = path(target).find(node => node.nodeType === 1 && down.includes(node)),
      detail = press.detail;
    if (!blocked && common?.isConnected) {
      if (button === 0) {
        fireClick(common, { ...init, detail }, true);
        if (detail === 2) dispatch(common, trusted(new MouseEvent('dblclick', { ...init, detail })));
      } else if (
        dispatch(common, trusted(new PointerEvent('auxclick', { ...init, detail }))) &&
        button === 1
      ) {
        const link = path(common).find(
          node => /^(a|area)$/.test(node.localName) && node.hasAttribute('href')
        );
        if (link) openWindow(link.href, '', '', 'background-tab');
      }
    }
  }
  if (ended) {
    selectionDrag = null;
    press = null;
  }
  // The press changes its own state, so only later changes check the hover.
  if (name === 'pointerdown') hoverVersion = version;
  return result;
};
