// Match Rust's top-layer protocol: op 9 for order, op 8 flags 4 (modal), 8 (popover), 16 (fullscreen).
const layer = (node, on) => {
  const i = topLayer.indexOf(node);
  if (i >= 0) topLayer.splice(i, 1);
  if (on) topLayer.push(node);
  op(9, node._id, on ? 1 : 0);
};
const flag = (node, bit, on) => formState(node, on ? node._bits | bit : node._bits & ~bit);
const drop = (list, node) => {
  const i = list.indexOf(node);
  if (i >= 0) list.splice(i, 1);
};
const toggled = (node, oldState, newState, source = null) => {
  if (node._toggle) {
    Object.assign(node._toggle, { newState, source });
    return;
  }
  const state = (node._toggle = { oldState, newState, source });
  setTimeout(() => {
    node._toggle = null;
    dispatch(node, new ToggleEvent('toggle', state));
  }, 0);
};
const popoverState = value =>
  value === null ? null : /^(auto|)$/i.test(value) ? 'auto' : /^hint$/i.test(value) ? 'hint' : 'manual';
const stackOf = node => (node._popover === 'hint' ? hints : autos);
const position = node => {
  const i = autos.indexOf(node);
  return i >= 0 ? i : hints.includes(node) ? autos.length + hints.indexOf(node) : -1;
};
const nearestPopover = (node, list) => {
  for (const item of node ? path(node) : []) if (list.includes(item)) return item;
  return null;
};
const ancestorPopover = (node, list, invoker) =>
  [path(node)[1], invoker]
    .map(item => nearestPopover(item, list))
    .reduce((a, b) => (b && (!a || list.indexOf(b) > list.indexOf(a)) ? b : a), null);
const hideAll = (list, end) => {
  for (let guard = 0; list.length && list.at(-1) !== end && guard < 1000; guard++)
    hidePopover(list.at(-1), false, true);
};
const hideUntil = end => {
  if (hints.includes(end)) return hideAll(hints, end);
  hideAll(hints, null);
  if (end === document || autos.includes(end)) hideAll(autos, end === document ? null : end);
};
const popoverReady = (node, showing) => {
  if (popoverState(node.getAttribute('popover')) === null)
    throw new DOMException('The element is not a popover', 'NotSupportedError');
  if (!!node._popover !== showing) return false;
  if (!node.isConnected || (node.localName === 'dialog' && node._modal) || fullscreens.includes(node))
    throw new DOMException(
      'The popover is not connected, or is a modal dialog or fullscreen',
      'InvalidStateError'
    );
  return true;
};
const showPopover = (node, source) => {
  if (
    !popoverReady(node, false) ||
    !dispatch(
      node,
      new ToggleEvent('beforetoggle', { cancelable: true, oldState: 'closed', newState: 'open', source })
    ) ||
    !popoverReady(node, false)
  )
    return;
  const mode = popoverState(node.getAttribute('popover'));
  if (mode === 'hint') hideAll(hints, ancestorPopover(node, hints, source));
  else if (mode === 'auto') hideUntil(ancestorPopover(node, autos, source) ?? document);
  if (popoverState(node.getAttribute('popover')) !== mode)
    throw new DOMException('The popover type changed while it opened', 'InvalidStateError');
  if (!popoverReady(node, false)) return;
  node._popover = mode;
  node._returnFocus = active;
  if (mode !== 'manual') {
    stackOf(node).push(node);
    watchers.push(node);
  }
  if (source || node._source) {
    node._source = source;
    call('dom.popoverSource', node._id, source?._id ?? 0);
  }
  flag(node, 8, true);
  layer(node, true);
  (node.hasAttribute('autofocus')
    ? node
    : [...node.querySelectorAll('[autofocus]')].find(focusable)
  )?.focus();
  toggled(node, 'closed', 'open', source);
};
const hidePopover = (node, focus, events, source = null) => {
  if (!node._popover) return;
  if (node._popover !== 'manual') hideAll(stackOf(node), node);
  if (events) {
    dispatch(node, new ToggleEvent('beforetoggle', { oldState: 'open', newState: 'closed', source }));
    if (node._popover && node._popover !== 'manual') hideAll(stackOf(node), node);
  }
  if (!node._popover) return;
  drop(stackOf(node), node);
  drop(watchers, node);
  node._popover = null;
  flag(node, 8, false);
  layer(node, false);
  if (events) toggled(node, 'open', 'closed', source);
  const previous = node._returnFocus;
  node._returnFocus = null;
  if (focus && previous?.isConnected && active && node.contains(active)) previous.focus();
};
const closeDialog = dialog => {
  drop(dialogs, dialog);
  drop(watchers, dialog);
  if (dialog._modal) {
    dialog._modal = false;
    flag(dialog, 4, false);
    layer(dialog, false);
  }
};
const openDialog = (dialog, modal) => {
  if (
    !dispatch(
      dialog,
      new ToggleEvent('beforetoggle', { cancelable: true, oldState: 'closed', newState: 'open' })
    ) ||
    dialog.open ||
    (modal && (!dialog.isConnected || dialog._popover))
  )
    return;
  toggled(dialog, 'closed', 'open');
  dialog.setAttribute('open', '');
  dialog._focus = active;
  dialogs.push(dialog);
  watchers.push(dialog);
  if (modal) {
    dialog._modal = true;
    flag(dialog, 4, true);
    layer(dialog, true);
  }
  hideUntil(ancestorPopover(dialog, hints, null) ?? ancestorPopover(dialog, autos, null) ?? document);
  (
    [...dialog.querySelectorAll('[autofocus]')].find(focusable) ??
    [...dialog.querySelectorAll('*')].find(focusable) ??
    dialog
  ).focus();
};
class HTMLDialogElement extends HTMLElement {
  get open() {
    return this.hasAttribute('open');
  }
  set open(value) {
    this.toggleAttribute('open', !!value);
  }
  get returnValue() {
    return this._returnValue ?? '';
  }
  set returnValue(value) {
    this._returnValue = String(value);
  }
  get closedBy() {
    const value = (this.getAttribute('closedby') ?? '').toLowerCase();
    return /^(any|closerequest|none)$/.test(value) ? value : this._modal ? 'closerequest' : 'none';
  }
  set closedBy(value) {
    this.setAttribute('closedby', value);
  }
  show() {
    if (this.open) {
      if (this._modal) throw new DOMException('The dialog is modal', 'InvalidStateError');
      return;
    }
    openDialog(this, false);
  }
  showModal() {
    if (this.open) {
      if (this._modal) return;
      throw new DOMException('The dialog is already open', 'InvalidStateError');
    }
    if (!this.isConnected) throw new DOMException('The dialog is not connected', 'InvalidStateError');
    if (this._popover) throw new DOMException('The dialog is a shown popover', 'InvalidStateError');
    openDialog(this, true);
  }
  close(result) {
    if (!this.open) return;
    dispatch(this, new ToggleEvent('beforetoggle', { oldState: 'open', newState: 'closed' }));
    if (!this.open) return;
    // Chrome fires `close` before `toggle`.
    setTimeout(() => dispatch(this, new Event('close')), 0);
    toggled(this, 'open', 'closed');
    this.removeAttribute('open');
    if (result !== undefined && result !== null) this.returnValue = result;
    const previous = this._focus;
    this._focus = null;
    if (previous?.isConnected && active && this.contains(active)) previous.focus();
  }
  requestClose(result) {
    if (this.open && dispatch(this, new Event('cancel', { cancelable: true }))) this.close(result);
  }
}
const referenced = (node, name, key) => {
  const set = node[key]?.deref();
  if (set && node.hasAttribute(name)) return set;
  const id = node.getAttribute(name);
  return id ? (node.getRootNode().getElementById?.(id) ?? null) : null;
};
const reference = (node, name, key, value) => {
  if (value === null || value === undefined) {
    node[key] = null;
    node.removeAttribute(name);
  } else {
    if (!(value instanceof Element)) throw new TypeError('Expected an Element');
    node[key] = new WeakRef(value);
    node.setAttribute(name, '');
  }
};
const commands = /^(toggle-popover|show-popover|hide-popover|show-modal|close|request-close)$/;
const invoked = node => {
  if (
    !(
      node instanceof HTMLButtonElement ||
      (node instanceof HTMLInputElement && /^(button|submit|reset|image)$/.test(node.type))
    ) ||
    disabled(node)
  )
    return null;
  const target = node.localName === 'button' && node.commandForElement;
  if (target) return /popover$/.test(node.command) && target.popover !== null ? target : null;
  if (
    node.form &&
    (node.localName === 'button' ? node.type === 'submit' : /^(submit|image)$/.test(node.type))
  )
    return null;
  const popover = node.popoverTargetElement;
  return popover?.popover ? popover : null;
};
const invoke = (button, target) => {
  const element = button.localName === 'button' ? button.commandForElement : null;
  if (element) {
    const command = button.command,
      custom = command.startsWith('--');
    if (
      !command ||
      (!custom &&
        element.popover === null &&
        !(
          element.localName === 'dialog' &&
          (command === 'show-modal' ? !element.open : /close$/.test(command) && element.open)
        ))
    )
      return;
    if (
      !dispatch(element, new CommandEvent('command', { cancelable: true, command, source: button })) ||
      !element.isConnected ||
      custom
    )
      return;
    if (command === 'hide-popover' || (command === 'toggle-popover' && element._popover))
      hidePopover(element, true, true, button);
    else if (/popover$/.test(command)) {
      if (
        !element._popover &&
        element.popover !== null &&
        !(element.localName === 'dialog' && element._modal) &&
        !fullscreens.includes(element)
      )
        showPopover(element, button);
    } else if (element.localName !== 'dialog') return;
    else if (command === 'show-modal') {
      if (!element.open && !element._popover) element.showModal();
    } else if (command === 'close') element.close(button.value);
    else element.requestClose(button.value);
    return;
  }
  const popover = invoked(button);
  if (!popover || (popover.contains(target) && button !== popover && popover.contains(button))) return;
  const action = button.popoverTargetAction;
  if (popover._popover) {
    if (action !== 'show') hidePopover(popover, true, true, button);
  } else if (
    action !== 'hide' &&
    popover.isConnected &&
    !(popover.localName === 'dialog' && popover._modal) &&
    !fullscreens.includes(popover)
  )
    showPopover(popover, button);
};
class CommandEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.command = String(options.command ?? '');
    this.source = options.source ?? null;
  }
}
for (const Type of [HTMLButtonElement, HTMLInputElement])
  Object.defineProperties(Type.prototype, {
    popoverTargetElement: {
      configurable: true,
      get() {
        return referenced(this, 'popovertarget', '_popoverTarget');
      },
      set(value) {
        reference(this, 'popovertarget', '_popoverTarget', value);
      }
    },
    popoverTargetAction: {
      configurable: true,
      get() {
        const value = (this.getAttribute('popovertargetaction') ?? '').toLowerCase();
        return value === 'show' || value === 'hide' ? value : 'toggle';
      },
      set(value) {
        this.setAttribute('popovertargetaction', value);
      }
    }
  });
Object.defineProperties(HTMLButtonElement.prototype, {
  commandForElement: {
    configurable: true,
    get() {
      return referenced(this, 'commandfor', '_commandFor');
    },
    set(value) {
      reference(this, 'commandfor', '_commandFor', value);
    }
  },
  command: {
    configurable: true,
    get() {
      const value = this.getAttribute('command') ?? '';
      return value.startsWith('--') ? value : commands.test(value.toLowerCase()) ? value.toLowerCase() : '';
    },
    set(value) {
      this.setAttribute('command', value);
    }
  }
});
Object.defineProperty(HTMLElement.prototype, 'popover', {
  configurable: true,
  get() {
    return popoverState(this.getAttribute('popover'));
  },
  set(value) {
    if (value === null) this.removeAttribute('popover');
    else this.setAttribute('popover', value);
  }
});
Object.assign(HTMLElement.prototype, {
  showPopover(options = {}) {
    popoverReady(this, false);
    showPopover(this, options?.source ?? null);
  },
  hidePopover() {
    if (popoverReady(this, true)) hidePopover(this, true, true);
  },
  togglePopover(options) {
    const force = typeof options === 'boolean' ? options : options?.force,
      source = typeof options === 'object' ? (options?.source ?? null) : null;
    if (this._popover && force !== true) {
      if (popoverReady(this, true)) hidePopover(this, true, true, source);
    } else if (!this._popover && force !== false) {
      popoverReady(this, false);
      showPopover(this, source);
    } else popoverReady(this, !this._popover);
    return !!this._popover;
  }
});
let pressedPopover = null,
  pressedDialog = null;
const exitFullscreen = (all, native = false) => {
  const exited = all ? fullscreens.splice(0) : fullscreens.splice(-1);
  for (const node of exited.reverse()) {
    flag(node, 16, false);
    layer(node, false);
  }
  if (!native && exited.length && !fullscreens.length) call('dom.fullscreen', false);
  return new Promise(resolve =>
    setTimeout(() => {
      for (const node of exited)
        dispatch(
          node.isConnected ? node : document,
          trusted(new Event('fullscreenchange', { bubbles: true, composed: true }))
        );
      resolve();
    }, 0)
  );
};
const requestFullscreen = function () {
  return new Promise((resolve, reject) => {
    if (
      !this.isConnected ||
      (this.localName === 'dialog' && this._modal) ||
      (this.namespaceURI !== XHTML && this.localName !== 'svg' && this.localName !== 'math')
    ) {
      setTimeout(() => {
        dispatch(
          this.isConnected ? this : document,
          trusted(new Event('fullscreenerror', { bubbles: true, composed: true }))
        );
        reject(new TypeError('The element cannot enter fullscreen'));
      }, 0);
      return;
    }
    if (fullscreens.at(-1) === this) return resolve();
    if (this._popover) hidePopover(this, true, true);
    hideUntil(document);
    const first = !fullscreens.length;
    drop(fullscreens, this);
    fullscreens.push(this);
    flag(this, 16, true);
    layer(this, true);
    if (first) call('dom.fullscreen', true);
    setTimeout(() => {
      dispatch(this, trusted(new Event('fullscreenchange', { bubbles: true, composed: true })));
      resolve();
    }, 0);
  });
};
Object.assign(Element.prototype, {
  requestFullscreen,
  webkitRequestFullscreen: requestFullscreen,
  webkitRequestFullScreen: requestFullscreen
});
class HTMLDetailsElement extends HTMLElement {
  get open() {
    return this.hasAttribute('open');
  }
  set open(value) {
    this.toggleAttribute('open', !!value);
  }
}
class HTMLLabelElement extends HTMLElement {
  get htmlFor() {
    return this.getAttribute('for') ?? '';
  }
  set htmlFor(value) {
    this.setAttribute('for', value);
  }
  get control() {
    return labelControl(this);
  }
  get form() {
    return this.control?.form ?? null;
  }
}
const resolved = value => {
  try {
    return new URL(value, document.baseURI).href;
  } catch {
    return value;
  }
};
class HTMLTemplateElement extends HTMLElement {
  get content() {
    if (!this._content) {
      this._content = new DocumentFragment();
      this._content.append(...this._m.kids.map(of));
    }
    return this._content;
  }
  get innerHTML() {
    return serialize(this.content._m, true);
  }
  set innerHTML(value) {
    setHTML(this.content, value, true);
  }
  cloneNode(deep = false) {
    const clone = super.cloneNode(false);
    if (deep) clone.content.append(this.content.cloneNode(true));
    return clone;
  }
}
