class ImageData {
  constructor(data, width, height) {
    if (typeof data === 'number') {
      height = width;
      width = data;
      data = new Uint8ClampedArray(width * height * 4);
    } else {
      if (!(data instanceof Uint8ClampedArray)) throw new TypeError('Expected Uint8ClampedArray');
      height ??= data.length / (width * 4);
    }
    if (
      !Number.isInteger(width) ||
      !Number.isInteger(height) ||
      width <= 0 ||
      height <= 0 ||
      data.length !== width * height * 4
    )
      throw new DOMException('Invalid image dimensions', 'IndexSizeError');
    Object.assign(this, { data, width, height, colorSpace: 'srgb' });
  }
}
// Match render's dimension(): leading HTML non-negative integers after whitespace and an optional +.
const canvasSize = (value, fallback) => {
  const digits = /^[\t\n\f\r ]*\+?(\d+)/.exec(value ?? '')?.[1],
    size = digits ? Number(digits) : NaN;
  return size <= 2147483647 ? size : fallback;
};
let webglWarned = false;
class HTMLCanvasElement extends HTMLElement {
  get clientWidth() {
    const width = this.getBoundingClientRect().width;
    if (width) return width / zoomOf(this);
    const value = getComputedStyle(this).width;
    return /^\d+(?:\.\d+)?px$/.test(value) ? parseFloat(value) : this.width;
  }
  get clientHeight() {
    const height = this.getBoundingClientRect().height;
    if (height) return height / zoomOf(this);
    const value = getComputedStyle(this).height;
    return /^\d+(?:\.\d+)?px$/.test(value) ? parseFloat(value) : this.height;
  }
  get width() {
    return canvasSize(this.getAttribute('width'), 300);
  }
  set width(v) {
    if (this._offscreen) throw transferred();
    this.setAttribute('width', Number(v) >>> 0);
  }
  get height() {
    return canvasSize(this.getAttribute('height'), 150);
  }
  set height(v) {
    if (this._offscreen) throw transferred();
    this.setAttribute('height', Number(v) >>> 0);
  }
  setAttribute(name, value) {
    super.setAttribute(name, value);
    if (name === 'width' || name === 'height') this._context?._resize();
  }
  toDataURL(type, quality) {
    this._context?._flush?.();
    return call('dom.canvasURL', this._id, false, String(type).toLowerCase(), quality);
  }
  toBlob(callback, type, quality) {
    if (typeof callback !== 'function') throw new TypeError('Expected a callback');
    this._context?._flush?.();
    const [bytes, mime] = call('dom.canvasURL', this._id, true, String(type).toLowerCase(), quality);
    setTimeout(() => callback(new Blob([bytes], { type: mime })));
  }
  getContext(type, options) {
    if (this._offscreen) throw transferred();
    if (['webgl', 'webgl2', 'experimental-webgl', 'experimental-webgl2'].includes(type)) {
      if (!webglWarned) {
        webglWarned = true;
        console.warn('WebGL is not supported: getContext() returns null. Use WebGPU or Canvas 2D');
      }
      return null;
    }
    return canvasContext(this, type, options, CanvasRenderingContext2D);
  }
  transferControlToOffscreen() {
    if (this._contextType || this._offscreen)
      throw new DOMException('The canvas has a context or was already transferred', 'InvalidStateError');
    this._offscreen = true;
    const offscreen = new OffscreenCanvas(0, 0);
    offscreen._node = this;
    return offscreen;
  }
  get content() {
    return this.getAttribute('content')?.toLowerCase() === 'drawable' ? 'drawable' : 'fallback';
  }
  set content(value) {
    this.setAttribute('content', value);
  }
  requestPaint() {
    paintRequests.add(this);
    host('dom.requestPaint');
  }
  captureElementImage(element) {
    const node = canvasNode(0, 0),
      size = snapshotOf(this, element, node._id);
    node.setAttribute('width', size[2]);
    node.setAttribute('height', size[3]);
    return Object.assign(Object.create(ElementImage.prototype), {
      _node: node,
      _size: size,
      _element: element
    });
  }
  updateElementGeometry(element, options = {}) {
    placeElement(this, drawnElement(this, element), options);
  }
  clearElementGeometry(element) {
    call('dom.drawn', drawnElement(this, element)._id, 'clear');
  }
  getElementTransform(element) {
    return new DOMMatrix(call('dom.drawn', drawnElement(this, element)._id, 'get') ?? undefined);
  }
  getElementImageDefaultSize(element) {
    const size = snapshotOf(this, element),
      [kx, ky] = gridScale(this, size);
    return { width: size[0] * kx, height: size[1] * ky };
  }
}
// html-in-canvas: a canvas with `content="drawable"` lays out its children, and the page draws those with a
// `drawable` attribute. The native side keeps a snapshot of each one, and SNAPSHOT plus its node draws it.
const SNAPSHOT = 2 ** 32,
  paintRequests = new Set(),
  geometryUpdates = new Map();
const canvasOf = element => {
  const canvas = element.hasAttribute('drawable') ? element.parentElement?.closest('canvas') : null;
  return canvas?.content === 'drawable' ? canvas : null;
};
const drawnElement = (canvas, element) => {
  const target = element instanceof ElementImage ? element._element : element;
  if (!(target instanceof Element))
    throw new TypeError('Expected an element or an ElementImage of this page');
  if (canvasOf(target) !== canvas)
    throw new DOMException('The element is not a drawable element of this canvas', 'InvalidStateError');
  return target;
};
// The size of the snapshot of an element in CSS pixels, then in its own pixels.
const snapshotOf = (canvas, element, copy) => {
  if (element instanceof ElementImage) {
    if (!element._node) throw new DOMException('The ElementImage is closed', 'InvalidStateError');
    return element._size;
  }
  const size = call('dom.snapshot', drawnElement(canvas, element)._id, copy);
  if (!size)
    throw new DOMException('The element has no snapshot yet. Draw it in a paint event', 'InvalidStateError');
  return size;
};
// Canvas pixels per CSS pixel. A canvas that the page doesn't show draws a snapshot pixel for pixel.
const gridScale = (canvas, [width, height, pixelWidth, pixelHeight]) => {
  if (canvas instanceof HTMLCanvasElement && canvas.isConnected) {
    const [, , clientWidth, clientHeight, top, right, bottom, left] = client(canvas),
      w = clientWidth - left - right,
      h = clientHeight - top - bottom;
    if (w > 0 && h > 0) return [canvas.width / w, canvas.height / h];
  }
  return [pixelWidth / width, pixelHeight / height];
};
// An OffscreenCanvas places its elements together in a microtask, then tells its canvas element.
const placeElement = (canvas, element, { canvasTransform, canvasClip, preserveHitTestOrder } = {}) => {
  const place = () =>
    call(
      'dom.drawn',
      element._id,
      'set',
      canvasTransform == null ? null : DOMMatrix.fromMatrix(canvasTransform)._m,
      canvasClip == null
        ? null
        : [canvasClip.x ?? 0, canvasClip.y ?? 0, canvasClip.width ?? 0, canvasClip.height ?? 0],
      !!preserveHitTestOrder
    );
  if (canvas instanceof HTMLCanvasElement) return place();
  const owner = canvas._node;
  if (!(owner instanceof HTMLCanvasElement)) return;
  if (!geometryUpdates.has(owner))
    microtask(() => {
      const updates = geometryUpdates.get(owner);
      geometryUpdates.delete(owner);
      for (const update of updates.values()) update();
      owner.dispatchEvent(
        new ElementGeometryUpdateEvent('elementgeometryupdate', {
          elements: [...updates.keys()].filter(element => element.isConnected)
        })
      );
    });
  (geometryUpdates.get(owner) ?? geometryUpdates.set(owner, new Map()).get(owner)).set(element, place);
};
class ElementImage {
  constructor() {
    throw new TypeError('Illegal constructor');
  }
  close() {
    if (!this._node) return;
    for (const context of bitmapDraws) context._flush();
    call('dom.canvas', this._node._id, null);
    this._node = null;
  }
  _detach() {
    this.close();
  }
  _wire() {
    if (!this._node) throw new DOMException('The ElementImage is closed', 'DataCloneError');
    return [this._size, call('dom.canvasPixels', this._node._id, 0, 0, this._size[2], this._size[3], true)];
  }
  static _revive(size, bytes) {
    const node = canvasNode(size[2], size[3]);
    call('dom.canvasAdopt', node._id, bytes);
    return Object.assign(Object.create(ElementImage.prototype), { _node: node, _size: size });
  }
}
class CanvasPaintEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.changedElements = Object.freeze([...(options.changedElements ?? [])]);
  }
}
class ElementGeometryUpdateEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.elements = Object.freeze([...(options.elements ?? [])]);
  }
}
// Runs after a frame with the drawable elements that draw otherwise than before. Canvases inside others paint first.
internal.__appsPaint = ids => {
  if (transition?._phase === 'captured') runUpdate(transition);
  const changed = new Map();
  for (const canvas of paintRequests) changed.set(canvas, []);
  paintRequests.clear();
  for (const id of ids) {
    const element = wrap(id),
      canvas = element?.isConnected ? canvasOf(element) : null;
    if (canvas) (changed.get(canvas) ?? changed.set(canvas, []).get(canvas)).push(element);
  }
  for (const [canvas, changedElements] of [...changed].sort(([a], [b]) =>
    a.compareDocumentPosition(b) & 4 ? 1 : -1
  ))
    canvas.dispatchEvent(new CanvasPaintEvent('paint', { changedElements }));
};
internal.__appsElementImage = source => {
  if (source instanceof ElementImage) return source;
  const canvas = source instanceof Element ? canvasOf(source) : null;
  if (!canvas)
    throw new DOMException('The source is not a drawable element of a canvas', 'InvalidStateError');
  return canvas.captureElementImage(source);
};
const transferred = () => new DOMException('The canvas was transferred', 'InvalidStateError');
const canvasContext = (canvas, type, options, Context2D) => {
  if (canvas._contextType && canvas._contextType !== type) return null;
  if (!['webgpu', '2d', 'bitmaprenderer'].includes(type)) return null;
  canvas._contextType = type;
  return (canvas._context ??=
    type === '2d'
      ? new Context2D(canvas, options)
      : type === 'bitmaprenderer'
        ? new ImageBitmapRenderingContext(canvas)
        : new GPUCanvasContext(canvas, canvas._id));
};
// Flush queued draws before bitmap closure. A flush per draw redraws the canvas for every sprite.
const bitmapDraws = new Set();
const drawable = image =>
  image instanceof HTMLImageElement ||
  image instanceof HTMLCanvasElement ||
  image instanceof HTMLVideoElement ||
  image instanceof OffscreenCanvas ||
  image instanceof ImageBitmap;
const imageSize = image => [
  image.videoWidth ?? image.naturalWidth ?? image.width,
  image.videoHeight ?? image.naturalHeight ?? image.height
];
const canvasNode = (width, height) => {
  const node = document.createElement('apps-canvas');
  node.setAttribute('width', width);
  node.setAttribute('height', height);
  return node;
};
const bitmapOf = node => Object.assign(Object.create(ImageBitmap.prototype), { _node: node });
class ImageBitmap {
  constructor() {
    throw new TypeError('Illegal constructor');
  }
  get width() {
    return this._node ? canvasSize(this._node.getAttribute('width'), 0) : 0;
  }
  get height() {
    return this._node ? canvasSize(this._node.getAttribute('height'), 0) : 0;
  }
  get _id() {
    return this._node?._id;
  }
  close() {
    if (!this._node) return;
    for (const context of bitmapDraws) context._flush();
    call('dom.canvas', this._id, null);
    this._node = null;
  }
  _detach() {
    this.close();
  }
  _wire() {
    if (!this._node) throw new DOMException('The ImageBitmap is closed', 'DataCloneError');
    const { width, height } = this;
    return [width, height, call('dom.canvasPixels', this._id, 0, 0, width, height, true)];
  }
  static _revive(width, height, bytes) {
    const node = canvasNode(width, height);
    call('dom.canvasAdopt', node._id, bytes);
    return bitmapOf(node);
  }
}
class ImageBitmapRenderingContext {
  constructor(canvas) {
    this.canvas = canvas;
  }
  transferFromImageBitmap(bitmap) {
    if (bitmap !== null && !(bitmap instanceof ImageBitmap)) throw new TypeError('Expected an ImageBitmap');
    if (bitmap && !bitmap.width) throw new DOMException('The ImageBitmap is closed', 'InvalidStateError');
    if (bitmap) {
      for (const context of bitmapDraws) context._flush();
      call('dom.canvasTake', bitmap._id, this.canvas._id);
      bitmap.close();
    } else call('dom.canvas', this.canvas._id, null);
    this.canvas._commit?.();
  }
  _resize() {
    call('dom.canvas', this.canvas._id, null);
  }
}
let placeholders = false;
class OffscreenCanvas extends EventTarget {
  constructor(width, height) {
    super();
    if (arguments.length < 2) throw new TypeError('OffscreenCanvas needs a width and a height');
    this._node = canvasNode(0, 0);
    this.width = width;
    this.height = height;
  }
  get _id() {
    return this._node?._id;
  }
  get width() {
    return this._node ? canvasSize(this._node.getAttribute('width'), 300) : 0;
  }
  get height() {
    return this._node ? canvasSize(this._node.getAttribute('height'), 150) : 0;
  }
  set width(value) {
    this._node?.setAttribute('width', offscreenSize(value));
    this._context?._resize();
  }
  set height(value) {
    this._node?.setAttribute('height', offscreenSize(value));
    this._context?._resize();
  }
  getContext(type, options) {
    if (!this._node) throw transferred();
    return canvasContext(this, type, options, OffscreenCanvasRenderingContext2D);
  }
  updateElementGeometry(element, options = {}) {
    const target = element instanceof ElementImage ? element._element : element;
    if (target instanceof Element) placeElement(this, drawnElement(this._node, target), options);
  }
  clearElementGeometry(element) {
    const target = element instanceof ElementImage ? element._element : element;
    if (target instanceof Element) this._node.clearElementGeometry(target);
  }
  getElementImageDefaultSize(element) {
    const size = snapshotOf(this._node, element),
      [kx, ky] = gridScale(this._node, size);
    return { width: size[0] * kx, height: size[1] * ky };
  }
  transferToImageBitmap() {
    const { width, height } = this;
    if (!this._context || !width || !height)
      throw new DOMException('The canvas has no context or no pixels', 'InvalidStateError');
    this._context._flush?.();
    this._context._release?.();
    const node = canvasNode(width, height);
    call('dom.canvasTake', this._id, node._id);
    return bitmapOf(node);
  }
  async convertToBlob(options) {
    if (!this._node) throw transferred();
    if (!this.width || !this.height) throw new DOMException('The canvas has no pixels', 'IndexSizeError');
    this._context?._flush?.();
    const [bytes, mime] = call(
      'dom.canvasURL',
      this._id,
      true,
      String(options?.type).toLowerCase(),
      options?.quality
    );
    return new Blob([bytes], { type: mime });
  }
  _commit() {
    if (!this._linked || this._committing) return;
    this._committing = true;
    setTimeout(() => {
      this._committing = false;
      if (this._node) call('dom.canvasCommit', this._id);
    }, 0);
  }
  _pump() {
    if (!this._linked) return;
    this._frameAt = performance.now();
    if (this._pumping) return;
    this._pumping = true;
    const pump = () => {
      if (this._node) call('dom.canvasCommit', this._id);
      if (this._node && performance.now() - this._frameAt < 100) setTimeout(pump, 4);
      else this._pumping = false;
    };
    setTimeout(pump, 4);
  }
  _detach() {
    this._node = null;
  }
  _wire() {
    if (!this._node || this._context)
      throw new DOMException(
        'A canvas with a context or that was transferred cannot be transferred',
        'InvalidStateError'
      );
    const linked = this._linked || this._node.localName === 'canvas';
    placeholders ||= linked;
    return [linked ? call('dom.canvasLink', this._id) : null, this.width, this.height];
  }
  static _revive(token, width, height) {
    const canvas = new OffscreenCanvas(width, height);
    if (token !== null) {
      call('dom.canvasBind', canvas._id, token);
      canvas._linked = true;
    }
    return canvas;
  }
}
const offscreenSize = value => {
  value = Number(value);
  if (!(value >= 0 && value <= Number.MAX_SAFE_INTEGER)) throw new TypeError('Invalid canvas size');
  return Math.trunc(value);
};
class OffscreenCanvasRenderingContext2D extends CanvasRenderingContext2D {}
globalThis.createImageBitmap = async (source, ...rest) => {
  const cropped = rest.length > 1;
  if (cropped && rest.length < 4) throw new TypeError('createImageBitmap needs a whole crop rectangle');
  const { imageOrientation, resizeWidth, resizeHeight, resizeQuality } = (cropped ? rest[4] : rest[0]) ?? {};
  let [sx = 0, sy = 0, sw, sh] = cropped ? rest.slice(0, 4).map(Math.trunc) : [];
  if (sw === 0 || sh === 0) throw new RangeError('The crop rectangle is empty');
  if (resizeWidth === 0 || resizeHeight === 0)
    throw new DOMException('The resized image is empty', 'InvalidStateError');
  let decoded;
  if (source instanceof Blob) {
    const image = document.createElement('img'),
      size = await decode(image, new Uint8Array(await source.arrayBuffer()));
    if (typeof size === 'string')
      throw new DOMException('The source image could not be decoded', 'InvalidStateError');
    image._dimensions = size;
    source = image;
    decoded = image;
  } else if (source instanceof ImageData) {
    const canvas = new OffscreenCanvas(source.width, source.height);
    canvas.getContext('2d').putImageData(source, 0, 0);
    source = canvas;
  } else if (!drawable(source))
    throw new TypeError('Expected an image, canvas, video, bitmap, blob or ImageData');
  else if (source instanceof HTMLVideoElement && source.readyState < 2)
    throw new DOMException('The video has no frame', 'InvalidStateError');
  const [iw, ih] = imageSize(source);
  if (!iw || !ih) throw new DOMException('The image has no pixels', 'InvalidStateError');
  sw ??= iw;
  sh ??= ih;
  if (sw < 0) {
    sx += sw;
    sw = -sw;
  }
  if (sh < 0) {
    sy += sh;
    sh = -sh;
  }
  const width = resizeWidth ?? (resizeHeight ? Math.ceil((sw * resizeHeight) / sh) : sw),
    height = resizeHeight ?? (resizeWidth ? Math.ceil((sh * resizeWidth) / sw) : sh);
  const canvas = new OffscreenCanvas(width, height),
    context = canvas.getContext('2d');
  context.imageSmoothingEnabled = resizeQuality !== 'pixelated' && (width !== sw || height !== sh);
  if (imageOrientation === 'flipY') {
    context.translate(0, height);
    context.scale(1, -1);
  }
  context.drawImage(source, sx, sy, sw, sh, 0, 0, width, height);
  context._flush();
  if (decoded) call('dom.canvas', decoded._id, null);
  return bitmapOf(canvas._node);
};
internal.__appsHandlers(OffscreenCanvas.prototype, ['contextlost', 'contextrestored']);
