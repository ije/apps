// Match Canvas::draw opcodes and argument counts in render/raster/canvas/mod.rs. Keep f64 precision for large
// coordinates.
class CanvasPath {
  arc(x, y, radius, start, end, counter = false) {
    if (radius < 0) throw new DOMException('The radius is negative', 'IndexSizeError');
    this._op(28, x, y, radius, start, end, counter ? 1 : 0);
  }
  ellipse(x, y, rx, ry, rotation, start, end, counter = false) {
    if (rx < 0 || ry < 0) throw new DOMException('The radius is negative', 'IndexSizeError');
    this._op(29, x, y, rx, ry, rotation, start, end, counter ? 1 : 0);
  }
  arcTo(x1, y1, x2, y2, radius) {
    if (radius < 0) throw new DOMException('The radius is negative', 'IndexSizeError');
    this._op(30, x1, y1, x2, y2, radius);
  }
  roundRect(x, y, width, height, radii = 0) {
    const list = (Array.isArray(radii) ? radii : [radii]).map(v =>
      typeof v === 'object' ? [+v.x || 0, +v.y || 0] : [+v, +v]
    );
    if (!list.length || list.length > 4 || list.some(r => r[0] < 0 || r[1] < 0))
      throw new RangeError('Invalid corner radii');
    const [a, b, c, d] =
      list.length === 1
        ? [list[0], list[0], list[0], list[0]]
        : list.length === 2
          ? [list[0], list[1], list[0], list[1]]
          : list.length === 3
            ? [list[0], list[1], list[2], list[1]]
            : list;
    const w = Math.abs(width),
      h = Math.abs(height),
      fit = (size, sum) => (sum > size ? size / sum : 1),
      k = Math.min(fit(w, a[0] + b[0]), fit(w, d[0] + c[0]), fit(h, a[1] + d[1]), fit(h, b[1] + c[1]));
    this._op(31, x, y, width, height, ...[a, b, c, d].flat().map(v => v * k));
  }
  closePath() {
    this._op(12);
  }
  moveTo(x, y) {
    this._op(13, x, y);
  }
  lineTo(x, y) {
    this._op(14, x, y);
  }
  rect(x, y, width, height) {
    this._op(17, x, y, width, height);
  }
  quadraticCurveTo(x1, y1, x, y) {
    this._op(15, x1, y1, x, y);
  }
  bezierCurveTo(x1, y1, x2, y2, x, y) {
    this._op(16, x1, y1, x2, y2, x, y);
  }
}
const fillRule = (rule = 'nonzero') => {
  if (rule !== 'nonzero' && rule !== 'evenodd') throw new TypeError(`'${rule}' is not a valid fill rule`);
  return +(rule === 'evenodd');
};
let pathIds = 0;
class Path2D extends CanvasPath {
  constructor(path) {
    super();
    this._ops = new Float64Array(16);
    this._size = 0;
    this._id = ++pathIds;
    if (path instanceof Path2D) this._push(path._ops.subarray(0, path._size));
    else if (path !== undefined) this._push(host('dom.path', String(path)));
  }
  _op(...values) {
    this._push(values);
  }
  _push(values) {
    const size = this._size + values.length;
    if (size > this._ops.length) {
      const grown = new Float64Array(Math.max(size, this._ops.length * 2));
      grown.set(this._ops.subarray(0, this._size));
      this._ops = grown;
    }
    this._ops.set(values, this._size);
    this._size = size;
  }
  addPath(path, transform) {
    if (!(path instanceof Path2D)) throw new TypeError('Expected a Path2D');
    const ops = path._ops.subarray(0, path._size),
      { a, b, c, d, e, f } = DOMMatrix.fromMatrix(transform);
    if ([a, b, c, d, e, f].every(Number.isFinite)) {
      this._push([0, 2, a, b, c, d, e, f]);
      this._push(ops);
      this._op(1);
    }
  }
}
class CanvasRenderingContext2D extends CanvasPath {
  constructor(canvas, options) {
    super();
    this.canvas = canvas;
    this._alpha = options?.alpha !== false;
    this._ops = new Float64Array(256);
    this._size = 0;
    this._texts = [];
    this._data = [];
    this._paths = new WeakMap();
    this._pathSize = 0;
    this._reset();
  }
  _reset() {
    this._state = {
      fillStyle: '#000000',
      strokeStyle: '#000000',
      font: '10px sans-serif',
      textAlign: 'start',
      textBaseline: 'alphabetic',
      globalAlpha: 1,
      lineWidth: 1,
      lineCap: 'butt',
      lineJoin: 'miter',
      miterLimit: 10,
      lineDash: [],
      lineDashOffset: 0,
      globalCompositeOperation: 'source-over',
      letterSpacing: '0px',
      wordSpacing: '0px',
      imageSmoothingEnabled: true,
      imageSmoothingQuality: 'low',
      shadowBlur: 0,
      shadowColor: 'rgba(0, 0, 0, 0)',
      shadowOffsetX: 0,
      shadowOffsetY: 0,
      filter: 'none',
      fontKerning: 'auto',
      fontStretch: 'normal',
      fontVariantCaps: 'normal',
      textRendering: 'auto',
      direction: 'inherit',
      lang: 'inherit'
    };
    this._stack = [];
  }
  _op(code, ...args) {
    const size = this._size;
    if (size + args.length >= this._ops.length) {
      const grown = new Float64Array(this._ops.length * 2 + args.length);
      grown.set(this._ops);
      this._ops = grown;
    }
    this._ops[size] = code;
    for (let i = 0; i < args.length; i++) this._ops[size + 1 + i] = args[i];
    this._size = size + 1 + args.length;
    if (!size) queueMicrotask(() => this._flush());
    else if (this._size > 1 << 18) this._flush();
  }
  // A draw from another 2D canvas reads its pixels when it runs, so that canvas flushes its readers before its pixels change.
  _read(source) {
    (source._readers ??= new Set()).add(this);
    (this._sources ??= new Set()).add(source);
  }
  _release() {
    const readers = this._readers;
    if (!readers) return;
    for (const reader of readers) reader._flush();
    this._readers = null;
  }
  _forget() {
    if (!this._sources) return;
    for (const source of this._sources) source._readers?.delete(this);
    this._sources = null;
  }
  _flush() {
    if (!this._size) return;
    this._release();
    this._forget();
    const ops = this._ops.subarray(0, this._size),
      text = this._texts.join(''),
      data = this._data;
    this._size = 0;
    this._texts.length = 0;
    this._data = [];
    bitmapDraws.delete(this);
    if (this.canvas.width && this.canvas.height) call('dom.canvas', this.canvas._id, ops, text, ...data);
    this.canvas._commit?.();
  }
  // Canvas::draw keeps each Path2D it gets until the context resets or sends more than about 8 MB of paths.
  _path(path) {
    if (!(path instanceof Path2D)) throw new TypeError('Expected a Path2D');
    if (this._paths.get(path) === path._size) return path._id;
    const reset = (this._pathSize += path._size) > 1 << 20;
    if (reset) {
      this._paths = new WeakMap();
      this._pathSize = path._size;
    }
    this._paths.set(path, path._size);
    this._data.push(path._ops.subarray(0, path._size));
    this._op(41, path._id, this._data.length - 1, +reset);
    return path._id;
  }
  _resize() {
    this._release();
    this._forget();
    this._size = 0;
    this._texts.length = 0;
    this._data = [];
    this._reset();
    this._paths = new WeakMap();
    this._pathSize = 0;
    call('dom.canvas', this.canvas._id, null);
  }
  save() {
    this._stack.push({ ...this._state });
    this._op(0);
  }
  restore() {
    if (this._stack.length) {
      this._state = this._stack.pop();
      this._op(1);
    }
  }
  setTransform(a, b, c, d, e, f) {
    if (arguments.length < 2) ({ a, b, c, d, e, f } = DOMMatrix.fromMatrix(a));
    this._op(3, a, b, c, d, e, f);
  }
  resetTransform() {
    this._op(3, 1, 0, 0, 1, 0, 0);
  }
  transform(a, b, c, d, e, f) {
    this._op(2, a, b, c, d, e, f);
  }
  scale(x, y) {
    this._op(2, x, 0, 0, y, 0, 0);
  }
  translate(x, y) {
    this._op(2, 1, 0, 0, 1, x, y);
  }
  rotate(a) {
    const cos = Math.cos(a),
      sin = Math.sin(a);
    this._op(2, cos, sin, -sin, cos, 0, 0);
  }
  fillRect(x, y, width, height) {
    this._op(21, x, y, width, height);
  }
  strokeRect(x, y, width, height) {
    this._op(22, x, y, width, height);
  }
  clearRect(x, y, width, height) {
    this._op(23, x, y, width, height);
  }
  fillText(text, x, y, maxWidth) {
    this._text(24, text, x, y, maxWidth);
  }
  strokeText(text, x, y, maxWidth) {
    this._text(27, text, x, y, maxWidth);
  }
  _text(code, text, x, y, maxWidth = Infinity) {
    text = String(text);
    if (arguments.length > 4 && arguments[4] !== undefined && !(Number.isFinite(+maxWidth) && maxWidth > 0))
      return;
    this._texts.push(alone(text));
    this._op(code, text.length, x, y, maxWidth);
  }
  measureText(text) {
    const state = this._state,
      [width, left, right, top, bottom, ascent, descent, emAscent, emDescent] = call(
        'dom.measureText',
        this.canvas._id,
        String(text),
        this.font,
        parseFloat(state.letterSpacing),
        parseFloat(state.wordSpacing)
      );
    const base =
        {
          top: emAscent,
          hanging: ascent * 0.8,
          middle: (emAscent - emDescent) / 2,
          bottom: -emDescent,
          ideographic: -descent
        }[state.textBaseline] ?? 0,
      anchor = width * ({ center: 0.5, right: 1, end: 1 }[state.textAlign] ?? 0);
    return Object.assign(Object.create(TextMetrics.prototype), {
      width,
      actualBoundingBoxLeft: left === right ? anchor : anchor - left,
      actualBoundingBoxRight: left === right ? -anchor : right - anchor,
      actualBoundingBoxAscent: top - base,
      actualBoundingBoxDescent: bottom + base,
      fontBoundingBoxAscent: ascent - base,
      fontBoundingBoxDescent: descent + base,
      emHeightAscent: emAscent - base,
      emHeightDescent: emDescent + base,
      hangingBaseline: ascent * 0.8 - base,
      alphabeticBaseline: -base,
      ideographicBaseline: -descent - base
    });
  }
  getContextAttributes() {
    return { alpha: this._alpha, colorSpace: 'srgb', desynchronized: false, willReadFrequently: false };
  }
  isContextLost() {
    return false;
  }
  drawFocusIfNeeded() {}
  reset() {
    this._resize();
  }
  getTransform() {
    this._flush();
    return new DOMMatrix(call('dom.canvasQuery', this.canvas._id));
  }
  isPointInPath(...args) {
    const id = args[0] instanceof Path2D ? this._path(args.shift()) : null,
      [x, y, rule] = args,
      evenOdd = !!fillRule(rule);
    if (!Number.isFinite(+x) || !Number.isFinite(+y)) return false;
    this._flush();
    return call('dom.canvasQuery', this.canvas._id, +x, +y, evenOdd, false, id);
  }
  isPointInStroke(...args) {
    const id = args[0] instanceof Path2D ? this._path(args.shift()) : null,
      [x, y] = args;
    if (!Number.isFinite(+x) || !Number.isFinite(+y)) return false;
    this._flush();
    return call('dom.canvasQuery', this.canvas._id, +x, +y, false, true, id);
  }
  createLinearGradient(x0, y0, x1, y1) {
    return new CanvasGradient([x0, y0, x1, y1]);
  }
  createRadialGradient(x0, y0, r0, x1, y1, r1) {
    if (r0 < 0 || r1 < 0) throw new DOMException('The radius is negative', 'IndexSizeError');
    return new CanvasGradient([x0, y0, r0, x1, y1, r1]);
  }
  createConicGradient(angle, x, y) {
    return new CanvasGradient([angle, x, y]);
  }
  createPattern(image, repetition) {
    if (!drawable(image)) throw new TypeError('Expected an image, canvas, video or bitmap');
    repetition = repetition === null || repetition === '' ? 'repeat' : String(repetition);
    if (!['repeat', 'repeat-x', 'repeat-y', 'no-repeat'].includes(repetition))
      throw new DOMException(`'${repetition}' is not a valid repetition`, 'SyntaxError');
    const [width, height] = imageSize(image);
    if (!width || !height || (image instanceof HTMLVideoElement && image.readyState < 2)) {
      if (image instanceof HTMLCanvasElement || image instanceof OffscreenCanvas)
        throw new DOMException('The canvas has no pixels', 'InvalidStateError');
      return null;
    }
    return Object.assign(Object.create(CanvasPattern.prototype), {
      _image: image,
      _size: [width, height],
      _repeat: [
        repetition === 'repeat' || repetition === 'repeat-x',
        repetition === 'repeat' || repetition === 'repeat-y'
      ],
      _matrix: new DOMMatrix()
    });
  }
  setLineDash(list) {
    list = Array.from(list, Number);
    if (!list.every(v => Number.isFinite(v) && v >= 0)) return;
    if (list.length % 2) list = [...list, ...list];
    this._state.lineDash = list;
    const text = list.join();
    this._texts.push(text);
    this._op(35, text.length);
  }
  getLineDash() {
    return [...this._state.lineDash];
  }
  createImageData(width, height) {
    if (width instanceof ImageData) return new ImageData(width.width, width.height);
    return new ImageData(width, height);
  }
  getImageData(x, y, width, height) {
    this._flush();
    x |= 0;
    y |= 0;
    width |= 0;
    height |= 0;
    if (!width || !height) throw new DOMException('Image dimensions must be nonzero', 'IndexSizeError');
    if (width < 0) {
      x += width;
      width = -width;
    }
    if (height < 0) {
      y += height;
      height = -height;
    }
    return new ImageData(
      new Uint8ClampedArray(call('dom.canvasPixels', this.canvas._id, x, y, width, height)),
      width,
      height
    );
  }
  putImageData(data, x, y) {
    if (!(data instanceof ImageData)) throw new TypeError('Expected ImageData');
    this._data.push(data.data.slice());
    this._op(26, this._data.length - 1, x | 0, y | 0, data.width, data.height);
  }
  drawImage(image, ...args) {
    if (!drawable(image)) throw new TypeError('Expected an image, canvas, video or bitmap');
    if (image instanceof HTMLVideoElement && image.readyState < 2) return;
    image._context?._flush?.();
    const [iw, ih] = imageSize(image);
    if (!iw || !ih) throw new DOMException('Image is not loaded', 'InvalidStateError');
    let sx = 0,
      sy = 0,
      sw = iw,
      sh = ih,
      dx,
      dy,
      dw = iw,
      dh = ih;
    if (args.length === 2) [dx, dy] = args;
    else if (args.length === 4) [dx, dy, dw, dh] = args;
    else if (args.length === 8) [sx, sy, sw, sh, dx, dy, dw, dh] = args;
    else throw new TypeError('Invalid drawImage arguments');
    if (sw < 0) {
      sx += sw;
      sw = -sw;
    }
    if (sh < 0) {
      sy += sh;
      sh = -sh;
    }
    if (dw < 0) {
      dx += dw;
      dw = -dw;
    }
    if (dh < 0) {
      dy += dh;
      dh = -dh;
    }
    const left = Math.max(sx, 0),
      top = Math.max(sy, 0),
      right = Math.min(sx + sw, iw),
      bottom = Math.min(sy + sh, ih),
      kx = dw / sw,
      ky = dh / sh;
    if (right <= left || bottom <= top) return;
    dx += (left - sx) * kx;
    dy += (top - sy) * ky;
    dw = (right - left) * kx;
    dh = (bottom - top) * ky;
    this._op(
      25,
      image === this.canvas ? -1 : image._id,
      iw,
      ih,
      left,
      top,
      right - left,
      bottom - top,
      dx,
      dy,
      dw,
      dh
    );
    if (image instanceof ImageBitmap) bitmapDraws.add(this);
    else if (image._context instanceof CanvasRenderingContext2D && image !== this.canvas)
      this._read(image._context);
    else if (image._context && image !== this.canvas) this._flush();
  }
  // The source rectangle is in CSS pixels from the border box of the element. Without a size, the element draws as
  // large as the page would show it.
  drawElementImage(element, ...args) {
    const options = args.length % 2 ? args.pop() : undefined,
      image = element instanceof ElementImage,
      canvas = this.canvas instanceof OffscreenCanvas ? this.canvas._node : this.canvas;
    if (![2, 4, 6, 8].includes(args.length)) throw new TypeError('Invalid drawElementImage arguments');
    const size = snapshotOf(canvas, element),
      [width, height] = size,
      [kx, ky] = gridScale(canvas, size);
    let sx = 0,
      sy = 0,
      sw = width,
      sh = height,
      dx,
      dy,
      dw,
      dh;
    if (args.length < 6) [dx, dy, dw, dh] = args;
    else [sx, sy, sw, sh, dx, dy, dw, dh] = args;
    dw ??= sw * kx;
    dh ??= sh * ky;
    const target = image ? element._element : element,
      to =
        !options?.preserveElementGeometry &&
        target?.isConnected &&
        this.getTransform()
          .translateSelf(dx, dy)
          .scaleSelf(dw / sw, dh / sh)
          .translateSelf(-sx, -sy);
    if (to)
      placeElement(this.canvas, target, {
        canvasTransform: new DOMMatrix().scaleSelf(1 / kx, 1 / ky).multiplySelf(to)
      });
    if (sw < 0) {
      sx += sw;
      sw = -sw;
    }
    if (sh < 0) {
      sy += sh;
      sh = -sh;
    }
    if (dw < 0) {
      dx += dw;
      dw = -dw;
    }
    if (dh < 0) {
      dy += dh;
      dh = -dh;
    }
    const left = Math.max(sx, 0),
      top = Math.max(sy, 0),
      right = Math.min(sx + sw, width),
      bottom = Math.min(sy + sh, height),
      fx = dw / sw,
      fy = dh / sh;
    if (right <= left || bottom <= top) return;
    this._op(
      25,
      image ? element._node._id : SNAPSHOT + element._id,
      width,
      height,
      left,
      top,
      right - left,
      bottom - top,
      dx + (left - sx) * fx,
      dy + (top - sy) * fy,
      (right - left) * fx,
      (bottom - top) * fy
    );
    if (image) bitmapDraws.add(this);
  }

  beginPath() {
    this._op(11);
  }
  fill(path, rule) {
    if (path instanceof Path2D) this._op(42, this._path(path), 18, fillRule(rule));
    else this._op(18, fillRule(path));
  }
  stroke(path) {
    if (path === undefined) this._op(19);
    else this._op(42, this._path(path), 19, 0);
  }
  clip(path, rule) {
    if (path instanceof Path2D) this._op(42, this._path(path), 20, fillRule(rule));
    else this._op(20, fillRule(path));
  }
}
// Both ops depend only on the text, so their answers are kept.
const canvasColors = new Map(),
  canvasFonts = new Map(),
  canvasCurrent = new Map();
const canvasParsed = (cache, op, value) => {
  let parsed = cache.get(value);
  if (parsed === undefined) {
    if (cache.size > 256) cache.clear();
    cache.set(value, (parsed = call(op, 0, value)));
  }
  return parsed;
};
// As in Chromium, `currentcolor` alone is the `color` of the inline style of a connected canvas element, else black.
// Inside a color function it is black, and an OffscreenCanvas rejects such a function.
const canvasColor = (context, value) => {
  if (/currentcolor/i.test(value)) {
    if (/^[\t\n\f\r ]*currentcolor[\t\n\f\r ]*$/i.test(value)) {
      // The inline color comes only from the style attribute, so its color is kept by the attribute text. As in Chromium, a `color-mix()` there is black.
      const style =
        context.canvas?.isConnected &&
        !(context instanceof OffscreenCanvasRenderingContext2D) &&
        context.canvas.getAttribute('style');
      if (!style) return '#000000';
      let color = canvasCurrent.get(style);
      if (color === undefined) {
        if (canvasCurrent.size > 256) canvasCurrent.clear();
        const inline = context.canvas.style.getPropertyValue('color');
        canvasCurrent.set(
          style,
          (color =
            (!/^\s*color-mix\(/i.test(inline) && canvasParsed(canvasColors, 'dom.canvasColor', inline)) ||
            '#000000')
        );
      }
      return color;
    }
    if (context instanceof OffscreenCanvasRenderingContext2D) return null;
    value = value.replace(/currentcolor/gi, '#000');
  }
  const color = canvasParsed(canvasColors, 'dom.canvasColor', value);
  return color === null || /^\s*(oklch|oklab|lab|lch|color)\(/i.test(value) ? color && value : color;
};
for (const [name, code] of [
  ['fillStyle', 4],
  ['strokeStyle', 5],
  ['font', 6],
  ['textAlign', 7],
  ['textBaseline', 8],
  ['globalAlpha', 9],
  ['lineWidth', 10]
])
  Object.defineProperty(CanvasRenderingContext2D.prototype, name, {
    get() {
      return this._state[name];
    },
    set(value) {
      if (code < 6 && (value instanceof CanvasGradient || value instanceof CanvasPattern)) {
        this._state[name] = value;
        const image = value._image;
        image?._context?._flush?.();
        const text = value._spec(image === this.canvas ? -1 : image?._id);
        this._texts.push(text);
        this._op(code, text.length);
        if (image instanceof ImageBitmap) bitmapDraws.add(this);
        else if (image?._context instanceof CanvasRenderingContext2D && image !== this.canvas)
          this._read(image._context);
        else if (image?._context && image !== this.canvas) this._flush();
        return;
      }
      if (code === 6) {
        value = canvasParsed(canvasFonts, 'dom.canvasFont', String(value));
        if (value === null) return;
      } else if (code < 9) value = String(value);
      else if (
        ((value = Number(value)), !(code === 9 ? value >= 0 && value <= 1 : value > 0 && value < Infinity))
      )
        return;
      if (code < 6 && (value = canvasColor(this, value)) === null) return;
      if (this._state[name] === value) return;
      this._state[name] = value;
      if (code < 9) {
        this._texts.push(alone(value));
        this._op(code, value.length);
      } else this._op(code, value);
    }
  });
for (const [name, code, list] of [
  ['lineCap', 32, 'butt round square'],
  ['lineJoin', 33, 'miter round bevel'],
  [
    'globalCompositeOperation',
    37,
    'source-over source-in source-out source-atop destination-over destination-in destination-out destination-atop lighter copy xor multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity'
  ]
]) {
  const values = new Set(list.split(' '));
  Object.defineProperty(CanvasRenderingContext2D.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._state[name];
    },
    set(value) {
      value = String(value);
      if (!values.has(value) || this._state[name] === value) return;
      this._state[name] = value;
      this._texts.push(value);
      this._op(code, value.length);
    }
  });
}
for (const [name, code, valid] of [
  ['miterLimit', 34, v => v > 0 && v < Infinity],
  ['lineDashOffset', 36, Number.isFinite]
])
  Object.defineProperty(CanvasRenderingContext2D.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._state[name];
    },
    set(value) {
      value = Number(value);
      if (valid(value)) {
        this._state[name] = value;
        this._op(code, value);
      }
    }
  });
for (const [name, code] of [
  ['letterSpacing', 38],
  ['wordSpacing', 39]
])
  Object.defineProperty(CanvasRenderingContext2D.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._state[name];
    },
    set(value) {
      const px = /^(-?[\d.]+)px$/.exec(String(value).trim());
      if (px) {
        this._state[name] = `${+px[1]}px`;
        this._op(code, +px[1]);
      }
    }
  });
Object.defineProperty(CanvasRenderingContext2D.prototype, 'imageSmoothingEnabled', {
  configurable: true,
  enumerable: true,
  get() {
    return this._state.imageSmoothingEnabled;
  },
  set(value) {
    this._state.imageSmoothingEnabled = !!value;
    this._op(40, value ? 1 : 0);
  }
});
for (const [name, valid] of [
  ['shadowColor', () => true],
  ['shadowBlur', v => v >= 0 && v < Infinity],
  ['shadowOffsetX', Number.isFinite],
  ['shadowOffsetY', Number.isFinite]
])
  Object.defineProperty(CanvasRenderingContext2D.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._state[name];
    },
    set(value) {
      value = name === 'shadowColor' ? canvasColor(this, String(value)) : Number(value);
      if (value === null || !valid(value)) return;
      const state = this._state;
      state[name] = value;
      this._texts.push(state.shadowColor);
      this._op(43, state.shadowColor.length, state.shadowBlur, state.shadowOffsetX, state.shadowOffsetY);
    }
  });
// Of the filter functions, only `blur()` draws: other values keep their text and draw without a filter.
Object.defineProperty(CanvasRenderingContext2D.prototype, 'filter', {
  configurable: true,
  enumerable: true,
  get() {
    return this._state.filter;
  },
  set(value) {
    value = String(value);
    const blur = /^\s*blur\(\s*([\d.]+)(px)?\s*\)\s*$/i.exec(value);
    if (value.trim() !== 'none' && !blur && !CSS.supports('filter', value)) return;
    this._state.filter = value;
    this._op(44, blur ? Number(blur[1]) : 0);
  }
});
for (const name of [
  'imageSmoothingQuality',
  'fontKerning',
  'fontStretch',
  'fontVariantCaps',
  'textRendering',
  'direction',
  'lang'
])
  Object.defineProperty(CanvasRenderingContext2D.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._state[name];
    },
    set(value) {
      this._state[name] = value;
    }
  });
class CanvasGradient {
  constructor(shape) {
    this._shape = shape.map(Number);
    this._stops = [];
  }
  addColorStop(offset, color) {
    offset = Number(offset);
    if (!(offset >= 0 && offset <= 1)) throw new DOMException('The offset is out of range', 'IndexSizeError');
    this._stops.push([offset, String(color)]);
  }
  _spec() {
    return 'gradient:' + JSON.stringify([this._shape, [...this._stops].sort((a, b) => a[0] - b[0])]);
  }
}
class CanvasPattern {
  constructor() {
    throw new TypeError('Illegal constructor');
  }
  setTransform(matrix) {
    matrix = DOMMatrix.fromMatrix(matrix);
    if ([matrix.a, matrix.b, matrix.c, matrix.d, matrix.e, matrix.f].every(Number.isFinite))
      this._matrix = matrix;
  }
  _spec(id) {
    const { a, b, c, d, e, f } = this._matrix;
    return 'pattern:' + JSON.stringify([id, ...this._size, ...this._repeat.map(Number), a, b, c, d, e, f]);
  }
}
class TextMetrics {}
