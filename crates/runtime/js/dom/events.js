class DOMRect {
  constructor(x = 0, y = 0, width = 0, height = 0) {
    this.x = x;
    this.y = y;
    this.width = width;
    this.height = height;
  }
  get left() {
    return Math.min(this.x, this.x + this.width);
  }
  get right() {
    return Math.max(this.x, this.x + this.width);
  }
  get top() {
    return Math.min(this.y, this.y + this.height);
  }
  get bottom() {
    return Math.max(this.y, this.y + this.height);
  }
  toJSON() {
    return {
      x: this.x,
      y: this.y,
      width: this.width,
      height: this.height,
      top: this.top,
      right: this.right,
      bottom: this.bottom,
      left: this.left
    };
  }
  static fromRect(r = {}) {
    return new this(r.x, r.y, r.width, r.height);
  }
}
class UIEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.view = options.view ?? null;
    this.detail = options.detail ?? 0;
  }
  get which() {
    return 0;
  }
}
const mouseFields = {
  screenX: 0,
  screenY: 0,
  clientX: 0,
  clientY: 0,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  button: 0,
  buttons: 0,
  relatedTarget: null,
  movementX: 0,
  movementY: 0
};
const layerOffset = (event, axis) => {
  for (let node = event.target; node?.nodeType === 1; node = node.parentElement)
    if (getComputedStyle(node).position !== 'static')
      return Math.floor(
        (axis ? event.clientY : event.clientX) - node.getBoundingClientRect()[axis ? 'top' : 'left']
      );
  return axis ? event.pageY : event.pageX;
};
class MouseEvent extends UIEvent {
  constructor(type, options = {}) {
    super(type, options);
    for (const key in mouseFields) this[key] = options[key] ?? mouseFields[key];
    // Like Chrome, mouse events have whole coordinates, and their offsets are rounded from the exact point. Pointer events keep fractions.
    if (
      (!(this instanceof PointerEvent) || /^(click|auxclick|contextmenu)$/.test(type)) &&
      (this.clientX % 1 || this.clientY % 1 || this.screenX % 1 || this.screenY % 1)
    ) {
      Object.assign(eventState(this), { x: this.clientX, y: this.clientY });
      for (const key of ['clientX', 'clientY', 'screenX', 'screenY']) this[key] = Math.floor(this[key]);
    }
  }
  get x() {
    return this.clientX;
  }
  get y() {
    return this.clientY;
  }
  get pageX() {
    return this.clientX + scrollX;
  }
  get pageY() {
    return this.clientY + scrollY;
  }
  get offsetX() {
    const target = this.target,
      x = eventState(this).x ?? this.clientX,
      offset = target?.getBoundingClientRect
        ? x - target.getBoundingClientRect().left - target.clientLeft * zoomOf(target)
        : x;
    return this instanceof PointerEvent && !/^(click|auxclick|contextmenu)$/.test(this.type)
      ? offset
      : Math.round(offset);
  }
  get offsetY() {
    const target = this.target,
      y = eventState(this).y ?? this.clientY,
      offset = target?.getBoundingClientRect
        ? y - target.getBoundingClientRect().top - target.clientTop * zoomOf(target)
        : y;
    return this instanceof PointerEvent && !/^(click|auxclick|contextmenu)$/.test(this.type)
      ? offset
      : Math.round(offset);
  }
  get which() {
    return eventState(this).which ?? this.button + 1;
  }
  // Like Chrome, relative to the nearest positioned box, or to the page.
  get layerX() {
    return layerOffset(this, 0);
  }
  get layerY() {
    return layerOffset(this, 1);
  }
  initMouseEvent(
    type,
    bubbles,
    cancelable,
    view,
    detail,
    screenX,
    screenY,
    clientX,
    clientY,
    ctrlKey,
    altKey,
    shiftKey,
    metaKey,
    button,
    relatedTarget
  ) {
    this.initEvent(type, bubbles, cancelable);
    Object.assign(this, {
      view,
      detail,
      screenX,
      screenY,
      clientX,
      clientY,
      ctrlKey,
      altKey,
      shiftKey,
      metaKey,
      button,
      relatedTarget
    });
  }
  getModifierState(key) {
    return !!this[{ Control: 'ctrlKey', Meta: 'metaKey', Alt: 'altKey', Shift: 'shiftKey' }[key]];
  }
}
class WheelEvent extends MouseEvent {
  constructor(type, options = {}) {
    super(type, options);
    this.deltaX = options.deltaX ?? 0;
    this.deltaY = options.deltaY ?? 0;
    this.deltaZ = options.deltaZ ?? 0;
    this.deltaMode = options.deltaMode ?? 0;
  }
}
for (const [name, value] of Object.entries({ DOM_DELTA_PIXEL: 0, DOM_DELTA_LINE: 1, DOM_DELTA_PAGE: 2 })) {
  WheelEvent[name] = value;
  WheelEvent.prototype[name] = value;
}
class ToggleEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.oldState = options.oldState ?? '';
    this.newState = options.newState ?? '';
    this.source = options.source ?? null;
  }
}
class ContentVisibilityAutoStateChangeEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.skipped = !!options.skipped;
  }
}
class SubmitEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.submitter = options.submitter ?? null;
  }
}
class TransitionEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.propertyName = String(options.propertyName ?? '');
    this.elapsedTime = Number(options.elapsedTime ?? 0);
    this.pseudoElement = String(options.pseudoElement ?? '');
  }
}
class AnimationEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.animationName = String(options.animationName ?? '');
    this.elapsedTime = Number(options.elapsedTime ?? 0);
    this.pseudoElement = String(options.pseudoElement ?? '');
  }
}
class HashChangeEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.oldURL = String(options.oldURL ?? '');
    this.newURL = String(options.newURL ?? '');
  }
}
class PopStateEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.state = options.state ?? null;
    this.hasUAVisualTransition = !!options.hasUAVisualTransition;
  }
}
const snapTargets = new WeakMap();
class SnapEvent extends Event {
  constructor(token, type, init) {
    if (token !== snapTargets) throw new TypeError("Failed to construct 'SnapEvent': Illegal constructor");
    super(type, init);
  }
  get snapTargetBlock() {
    return snapTargets.get(this)[0];
  }
  get snapTargetInline() {
    return snapTargets.get(this)[1];
  }
}
class PageTransitionEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.persisted = !!options.persisted;
  }
}
class StorageEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.key = options.key ?? null;
    this.oldValue = options.oldValue ?? null;
    this.newValue = options.newValue ?? null;
    this.url = String(options.url ?? '');
    this.storageArea = options.storageArea ?? null;
  }
}
class FormDataEvent extends Event {
  constructor(type, options = {}) {
    if (!(options?.formData instanceof FormData)) throw new TypeError('formData is required');
    super(type, options);
    this.formData = options.formData;
  }
}
class BeforeUnloadEvent extends Event {
  returnValue = '';
}
class KeyboardEvent extends UIEvent {
  constructor(type, options = {}) {
    super(type, options);
    const { bubbles, cancelable, composed, which, view, detail, ...fields } = options;
    Object.assign(
      this,
      {
        key: '',
        code: '',
        location: 0,
        keyCode: 0,
        charCode: 0,
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        repeat: false,
        isComposing: false
      },
      fields
    );
    if (which !== undefined) eventState(this).which = which;
  }
  get which() {
    return eventState(this).which ?? this.keyCode;
  }
  getModifierState(key) {
    return !!this[{ Control: 'ctrlKey', Meta: 'metaKey', Alt: 'altKey', Shift: 'shiftKey' }[key]];
  }
}
for (const [name, value] of Object.entries({
  DOM_KEY_LOCATION_STANDARD: 0,
  DOM_KEY_LOCATION_LEFT: 1,
  DOM_KEY_LOCATION_RIGHT: 2,
  DOM_KEY_LOCATION_NUMPAD: 3
})) {
  KeyboardEvent[name] = value;
  KeyboardEvent.prototype[name] = value;
}
class PointerEvent extends MouseEvent {
  constructor(type, options = {}) {
    super(type, options);
    Object.assign(this, {
      pointerId: options.pointerId ?? 0,
      width: options.width ?? 1,
      height: options.height ?? 1,
      pressure: options.pressure ?? (this.buttons ? 0.5 : 0),
      tangentialPressure: options.tangentialPressure ?? 0,
      tiltX: options.tiltX ?? 0,
      tiltY: options.tiltY ?? 0,
      twist: options.twist ?? 0,
      altitudeAngle: options.altitudeAngle ?? Math.PI / 2,
      azimuthAngle: options.azimuthAngle ?? 0,
      pointerType: options.pointerType ?? '',
      isPrimary: options.isPrimary ?? false
    });
  }
  getCoalescedEvents() {
    return [];
  }
  getPredictedEvents() {
    return [];
  }
}
class FocusEvent extends UIEvent {
  constructor(type, options = {}) {
    super(type, options);
    this.relatedTarget = options.relatedTarget ?? null;
  }
}
class InputEvent extends UIEvent {
  constructor(type, options = {}) {
    super(type, options);
    this.data = options.data ?? null;
    this.inputType = options.inputType ?? '';
    this.isComposing = !!options.isComposing;
    this.dataTransfer = options.dataTransfer ?? null;
    this._targetRanges = Array.from(options.targetRanges ?? []);
  }
  getTargetRanges() {
    return this._targetRanges.slice();
  }
}
const droppedDirectories = new WeakSet();
let setFiles, addFile;
class FileList {
  #files = [];
  static {
    const define = (list, value, i) =>
      Object.defineProperty(list, i, { value, enumerable: true, configurable: true });
    setFiles = (list, files) => {
      const old = list.#files;
      for (let i = files.length; i < old.length; i++) delete list[i];
      list.#files = files;
      files.forEach((value, i) => old[i] !== value && define(list, value, i));
      return list;
    };
    addFile = (list, file) => define(list, file, list.#files.push(file) - 1);
  }
  constructor(key) {
    if (key !== setFiles) throw new TypeError("Failed to construct 'FileList': Illegal constructor");
  }
  get length() {
    return this.#files.length;
  }
  item(index) {
    return this.#files[index >>> 0] ?? null;
  }
}
Object.defineProperty(FileList.prototype, Symbol.iterator, {
  configurable: true,
  writable: true,
  value: Array.prototype.values
});
const fileList = (files = []) => setFiles(new FileList(setFiles), files);
class DataTransfer {
  get files() {
    return this._files;
  }
  constructor() {
    this.dropEffect = 'none';
    this.effectAllowed = 'all';
    this._data = new Map();
    this._files = fileList();
    this.items = [];
    this.items.add = (value, type) => {
      if (value instanceof File) {
        addFile(this._files, value);
        const directory = droppedDirectories.has(value),
          item = {
            kind: 'file',
            type: value.type,
            getAsFile: () => value,
            getAsString: () => {},
            webkitGetAsEntry: () => ({
              isFile: !directory,
              isDirectory: directory,
              name: value.name,
              fullPath: '/' + value.name
            })
          };
        this.items.push(item);
        return item;
      }
      this.setData(type, String(value));
      return this.items.at(-1);
    };
    this.items.remove = index => {
      const item = this.items[index];
      if (item?.kind === 'file') {
        const files = [...this._files];
        files.splice(files.indexOf(item.getAsFile()), 1);
        setFiles(this._files, files);
      }
      this.items.splice(index, 1);
    };
    this.items.clear = () => {
      this.items.length = 0;
      setFiles(this._files, []);
      this._data.clear();
    };
  }
  get types() {
    return [...this._data.keys(), ...(this.items.some(item => item.kind === 'file') ? ['Files'] : [])];
  }
  getData(type) {
    return this._data.get(type === 'text' ? 'text/plain' : type) ?? '';
  }
  setData(type, data) {
    type = type === 'text' ? 'text/plain' : type;
    this._data.set(type, String(data));
    const item = {
      kind: 'string',
      type,
      getAsFile: () => null,
      getAsString: callback => queueMicrotask(() => callback(this.getData(type)))
    };
    const index = this.items.findIndex(item => item.type === type && item.kind === 'string');
    if (index < 0) this.items.push(item);
    else this.items[index] = item;
  }
  clearData(type) {
    if (type === undefined) {
      this._data.clear();
      this.items.splice(0, this.items.length, ...this.items.filter(item => item.kind === 'file'));
    } else {
      this._data.delete(type);
      const index = this.items.findIndex(item => item.type === type && item.kind === 'string');
      if (index >= 0) this.items.splice(index, 1);
    }
  }
}
class ClipboardEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.clipboardData = options.clipboardData ?? null;
  }
}
class DragEvent extends MouseEvent {
  constructor(type, options = {}) {
    super(type, options);
    this.dataTransfer = options.dataTransfer ?? null;
  }
}
class CompositionEvent extends UIEvent {
  constructor(type, options = {}) {
    super(type, options);
    this.data = options.data ?? '';
  }
}
