const labelable = rec =>
  /^(button|meter|output|progress|select|textarea)$/.test(rec.tag) ||
  (rec.tag === 'input' && rec.attrs.get('type')?.toLowerCase() !== 'hidden');
const labelControl = label => {
  const id = label.getAttribute('for'),
    control = id === null ? find(label._m, labelable) : id && label.getRootNode().getElementById?.(id);
  return control && labelable(control._m) ? control : null;
};
const disabled = (node, top) => {
  if (!/^(button|input|select|textarea|optgroup|option|fieldset)$/.test(node.localName) && !node._face)
    return false;
  for (
    let rec = node._m, child = null;
    rec && rec.tag[0] !== '#';
    child = rec, rec = rec === top ? null : rec.up
  )
    if (
      rec.attrs.has('disabled') &&
      (rec === node._m ||
        (rec.tag === 'fieldset' && rec.kids.find(kid => kid.tag === 'legend') !== child) ||
        (rec.tag === 'optgroup' && node.localName === 'option'))
    )
      return true;
  return false;
};
const activation = node => {
  const tag = node.localName;
  return (
    tag === 'button' ||
    tag === 'label' ||
    (tag === 'input' && /^(checkbox|radio|submit|reset|image|button|file)$/.test(node.type)) ||
    ((tag === 'a' || tag === 'area') && node._m.attrs.has('href')) ||
    (tag === 'summary' &&
      node._m.up?.tag === 'details' &&
      node._m.up.kids.find(kid => kid.tag === 'summary') === node._m)
  );
};
// Keep the scope of `root.querySelectorAll('input[name=...]')`: no template contents, no shadow trees.
const group = radio => {
  const name = radio.name,
    form = radio.form,
    root = radio.getRootNode();
  if (!name || root === radio) return [radio];
  const result = [],
    stack = [];
  for (let i = root._m.kids.length; i--;) stack.push(root._m.kids[i]);
  while (stack.length) {
    const rec = stack.pop();
    if (rec.tag === 'input' && rec.attrs.get('name') === name) {
      const other = of(rec);
      if (other.type === 'radio' && other.form === form) result.push(other);
    }
    if (rec.tag !== 'template') for (let i = rec.kids.length; i--;) stack.push(rec.kids[i]);
  }
  return result;
};
// Like Chrome, a box that the user can scroll takes the focus from scripts and the keyboard, not from a press.
const overflows = id =>
  marks[id] & 2 && 4 + id * 8 < limit && (geometry[10 + id * 8] > 0 || geometry[11 + id * 8] > 0);
const scroller = node => {
  const id = node._id,
    tag = node._m.tag;
  if (!overflows(id) || tag === 'html' || tag === 'body') return false;
  const style = getComputedStyle(node);
  return (
    (geometry[10 + id * 8] > 0 && /auto|scroll/.test(style.overflowX)) ||
    (geometry[11 + id * 8] > 0 && /auto|scroll/.test(style.overflowY))
  );
};
const focusable = (node, press) => {
  if (node?.nodeType !== 1 || !node.isConnected || disabled(node)) return false;
  laidOut();
  // As in Chrome, the contents that a `content-visibility: auto` box skips can take the focus, which shows them.
  if (marks[node._id] & 64) return false;
  const skipped = call('dom.skipped', node._id, false);
  if (skipped === 2 || skipped < 0 || (marks[node._id] & 16 && skipped !== 1)) return false;
  const rec = node._m,
    tag = rec.tag;
  return (
    /^\s*[+-]?\d/.test(rec.attrs.get('tabindex') ?? '') ||
    node.isContentEditable ||
    /^(select|textarea|button|iframe|dialog|terminal)$/.test(tag) ||
    (tag === 'input' && node.type !== 'hidden') ||
    ((tag === 'a' || tag === 'area') && rec.attrs.has('href')) ||
    (tag === 'summary' && activation(node)) ||
    (!press && scroller(node))
  );
};
// `:user-valid` and `:user-invalid` match with bit 256, which a change by the user and a submit of the form set.
const interacted = node => formState(node, node._bits | 256);
const edited = node => {
  if (!node._edited) {
    node._edited = true;
    node._before = node.value;
  }
};
const commit = node => {
  if (node._edited) {
    node._edited = false;
    interacted(node);
    if (node.value !== node._before) dispatch(node, trusted(new Event('change', { bubbles: true })));
  }
};
const selectors = (name, id, selector, first) => {
  try {
    return call(name, id, String(selector), first);
  } catch (error) {
    if (/^SyntaxError/.test(error?.message))
      throw new DOMException(error.message.replace(/^SyntaxError: /, ''), 'SyntaxError');
    throw error;
  }
};
const toggles = new Map();
const validated =
  /^(required|pattern|min|max|step|maxlength|minlength|type|multiple|size|value|name|selected|form)$/;
const attributeChanged = (element, name, oldValue, value) => {
  if (name === 'class') {
    if (readers && classReaders.size) noteClasses(element._m, oldValue, value);
    return;
  }
  if (readers && readAttrs.test(name)) {
    if (name === 'id' || name === 'name') nameShape++;
    wake(attrReaders.get(name === 'id' && element._m.tag === 'form' ? 'form id' : name), element._m);
  }
  if (faces && name === 'id' && element._m.tag === 'form')
    for (const other of all(element.getRootNode()._m, rec => {
      const form = rec.attrs.get('form');
      return !!form && (form === oldValue || form === value) && rec.tag.includes('-');
    }))
      if (other._face) faceChanged(other);
  // As in Chrome, a type that gains the selection API starts with the caret at the start.
  if (name === 'type' && element.localName === 'input' && element._files && element.type !== 'file')
    element._files = null;
  if (name === 'type' && element.localName === 'input' && selectable(element)) {
    const old = (oldValue ?? '').toLowerCase();
    if (!/^(text|search|tel|url|password)$/.test(inputTypes.has(old) ? old : 'text')) {
      element._start = element._end = 0;
      element._direction = 'none';
      if (active === element) call('dom.selection', element._id, 0, 0);
    }
  }
  if (shadows && name === 'slot') {
    signal(element.parentNode, element, oldValue ?? '');
    signal(element.parentNode, element);
  } else if (shadows && name === 'name' && element.localName === 'slot') {
    const root = element.getRootNode();
    if (root instanceof ShadowRoot) root._slots = null;
    if (root instanceof ShadowRoot && (slotted(root.host, oldValue ?? '') || slotted(root.host, value ?? '')))
      queueSlot(element);
  } else if (name === 'popover' && element._popover && popoverState(oldValue) !== popoverState(value))
    hidePopover(element, true, true);
  else if (name === 'open' && element.localName === 'dialog' && value === null) closeDialog(element);
  else if (
    name === 'checked' &&
    element.localName === 'input' &&
    !element._dirty &&
    (oldValue === null) !== (value === null)
  )
    setChecked(element, value !== null);
  else if (name === 'disabled') {
    if (faces)
      if (element._face) faceChanged(element);
      else if (element.localName === 'fieldset') reactions(element._m, 'formDisabledCallback');
  } else if (validated.test(name)) {
    if (name === 'form' && element._face) faceChanged(element);
    revalidate(element.localName === 'option' ? element.select : element);
    if ((name === 'name' || name === 'form') && element.localName === 'input' && element.type === 'radio') {
      const forms = new Set();
      for (const other of element
        .getRootNode()
        .querySelectorAll?.('input[name=' + quote(name === 'name' ? (oldValue ?? '') : element.name) + ']') ??
        [])
        if (other !== element && other.type === 'radio' && !forms.has(other.form)) {
          forms.add(other.form);
          revalidate(other);
        }
    }
  } else if (name === 'open' && element.localName === 'details' && (oldValue === null) !== (value === null)) {
    const pending = toggles.get(element),
      newState = value === null ? 'closed' : 'open';
    if (pending) pending.newState = newState;
    else {
      toggles.set(element, { oldState: value === null ? 'open' : 'closed', newState });
      setTimeout(() => {
        const state = toggles.get(element);
        toggles.delete(element);
        dispatch(element, new ToggleEvent('toggle', state));
      }, 0);
    }
  }
};
const fireClick = (target, init = {}, native = false) => {
  const event = new PointerEvent('click', {
    bubbles: true,
    cancelable: true,
    composed: true,
    view: window,
    pointerId: native ? 1 : -1,
    pointerType: native ? 'mouse' : '',
    ...init
  });
  eventState(event).trusted = native;
  return activateClick(target, event, init, native);
};
// Every `click` MouseEvent runs this, also from `dispatchEvent`, and Base UI's switches and checkboxes rely on that.
const activateClick = (target, event, init = {}, native = false) => {
  const activator = path(target).find(node => node.nodeType === 1 && activation(node)),
    kind = activator?.localName === 'input' ? activator.type : '';
  if (activator && disabled(activator)) return dispatch(target, event);
  const checked = node => node._checked ?? node.hasAttribute('checked');
  const previous =
      kind === 'checkbox'
        ? checked(activator)
        : kind === 'radio'
          ? (group(activator).find(checked) ?? null)
          : undefined,
    indeterminate = activator?.indeterminate;
  if (kind === 'checkbox') {
    setChecked(activator, !previous);
    activator.indeterminate = false;
  } else if (kind === 'radio') setChecked(activator, true);
  if (kind === 'checkbox' || kind === 'radio') activator._dirty = true;
  const allowed = dispatch(target, event);
  if (kind === 'checkbox' || kind === 'radio') {
    if (!allowed) {
      if (kind === 'checkbox') {
        setChecked(activator, previous);
        activator.indeterminate = indeterminate;
      } else if (previous) setChecked(previous, true);
      else setChecked(activator, false);
    } else if (kind === 'checkbox' || previous !== activator) {
      dispatch(activator, new Event('input', { bubbles: true, composed: true }));
      if (native) interacted(activator);
      dispatch(activator, new Event('change', { bubbles: true }));
    }
  } else if (allowed && activator) {
    const tag = activator.localName,
      type = tag === 'button' ? activator.type : kind;
    if (tag === 'label') {
      const control = labelControl(activator),
        list = path(target);
      let inner = false;
      for (let i = 0; list[i] !== activator && !inner; i++) {
        const node = list[i],
          name = node.localName;
        inner =
          /^(button|details|embed|iframe|label|select|textarea)$/.test(name) ||
          (name === 'input' && node.type !== 'hidden') ||
          ((name === 'audio' || name === 'video') && node.hasAttribute('controls')) ||
          (name === 'img' && node.hasAttribute('usemap'));
      }
      if (control && !inner && !control.contains(target) && !disabled(control)) {
        if (focusable(control)) {
          if (native && control !== active) {
            mouseFocus = true;
            hadKey = false;
          }
          control.focus();
        }
        fireClick(control, init, native);
      }
    } else if (tag === 'summary') activator.parentElement.open = !activator.parentElement.open;
    else if ((type === 'submit' || type === 'image') && activator.form)
      activator.form.requestSubmit(activator);
    else if (type === 'file') pickFiles(activator);
    else if (tag === 'button' || tag === 'input') {
      if (type === 'reset' && activator.form) activator.form.reset();
      invoke(activator, target);
    }
    // As in Chrome, a modifier click opens the link in a new window. On macOS Ctrl makes it a context menu click.
    else if (
      (tag === 'a' || tag === 'area') &&
      (event.metaKey ||
        event.shiftKey ||
        (event.ctrlKey && !navigator.platform.includes('Mac')) ||
        !/^(_self|_top|_parent)?$/i.test(activator.getAttribute('target') ?? ''))
    ) {
      const tab = event.metaKey || event.ctrlKey,
        name = activator.getAttribute('target') ?? '';
      openWindow(
        activator.href,
        /^_(self|top|parent)$/i.test(name) ? '' : name,
        '',
        tab
          ? event.shiftKey
            ? 'foreground-tab'
            : 'background-tab'
          : event.shiftKey
            ? 'new-window'
            : 'foreground-tab'
      );
    } else if (
      (tag === 'a' || tag === 'area') &&
      !activator.hasAttribute('download') &&
      activator.protocol !== 'javascript:'
    )
      location.assign(activator.href);
  }
  return allowed;
};
