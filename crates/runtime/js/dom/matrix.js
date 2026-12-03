const matrixFields = [
    'm11',
    'm12',
    'm13',
    'm14',
    'm21',
    'm22',
    'm23',
    'm24',
    'm31',
    'm32',
    'm33',
    'm34',
    'm41',
    'm42',
    'm43',
    'm44'
  ],
  plane = [0, 1, 4, 5, 12, 13];
const flat2D = m =>
  m[2] === 0 &&
  m[3] === 0 &&
  m[6] === 0 &&
  m[7] === 0 &&
  m[8] === 0 &&
  m[9] === 0 &&
  m[10] === 1 &&
  m[11] === 0 &&
  m[14] === 0 &&
  m[15] === 1;
class DOMMatrixReadOnly {
  constructor(init) {
    if ((init !== undefined && typeof init?.[Symbol.iterator] !== 'function') || typeof init === 'string') {
      init = String(init);
      const match = /^\s*matrix(?:3d)?\(([^)]*)\)\s*$/.exec(init);
      if (!match && !/^\s*(none)?\s*$/.test(init))
        throw new DOMException(`Failed to parse '${init}'`, 'SyntaxError');
      init = match?.[1].split(',');
    }
    const v = init === undefined ? [1, 0, 0, 1, 0, 0] : Array.from(init, Number);
    if (v.length === 6) {
      this._m = [v[0], v[1], 0, 0, v[2], v[3], 0, 0, 0, 0, 1, 0, v[4], v[5], 0, 1];
      this._2d = true;
    } else if (v.length === 16) {
      this._m = v;
      this._2d = false;
    } else throw new TypeError('A matrix needs 6 or 16 values');
  }
  static fromMatrix(init = {}) {
    const read = init instanceof DOMMatrixReadOnly,
      m = read
        ? init._m
        : matrixFields.map((name, i) => +(init[name] ?? init['abcdef'[plane.indexOf(i)]] ?? +(i % 5 === 0)));
    return Object.assign(new this(m), { _2d: read ? init._2d : (init.is2D ?? flat2D(m)) });
  }
  static fromFloat32Array(array) {
    return new this(array);
  }
  static fromFloat64Array(array) {
    return new this(array);
  }
  get is2D() {
    return this._2d;
  }
  get isIdentity() {
    return this._m.every((v, i) => v === +(i % 5 === 0));
  }
  transformPoint(point = {}) {
    const m = this._m,
      { x = 0, y = 0, z = 0, w = 1 } = point;
    return new DOMPoint(
      m[0] * x + m[4] * y + m[8] * z + m[12] * w,
      m[1] * x + m[5] * y + m[9] * z + m[13] * w,
      m[2] * x + m[6] * y + m[10] * z + m[14] * w,
      m[3] * x + m[7] * y + m[11] * z + m[15] * w
    );
  }
  flipX() {
    return this.multiply(new DOMMatrix([-1, 0, 0, 1, 0, 0]));
  }
  flipY() {
    return this.multiply(new DOMMatrix([1, 0, 0, -1, 0, 0]));
  }
  toFloat32Array() {
    return new Float32Array(this._m);
  }
  toFloat64Array() {
    return new Float64Array(this._m);
  }
  toString() {
    const m = this._m;
    return this._2d ? `matrix(${plane.map(i => m[i]).join(', ')})` : `matrix3d(${m.join(', ')})`;
  }
  toJSON() {
    const json = {};
    for (const name of [...'abcdef', ...matrixFields, 'is2D', 'isIdentity']) json[name] = this[name];
    return json;
  }
}
class DOMMatrix extends DOMMatrixReadOnly {
  multiplySelf(other) {
    const b = other instanceof DOMMatrixReadOnly ? other : DOMMatrix.fromMatrix(other);
    return this._mul(b._m, b._2d);
  }
  _mul(m, flat) {
    const a = this._m,
      out = new Array(16);
    for (let i = 0; i < 16; i++) {
      const r = i & 3,
        c = i & 12;
      out[i] = a[r] * m[c] + a[4 + r] * m[c + 1] + a[8 + r] * m[c + 2] + a[12 + r] * m[c + 3];
    }
    this._m = out;
    this._2d &&= flat;
    return this;
  }
  preMultiplySelf(other) {
    const matrix = DOMMatrix.fromMatrix(other).multiplySelf(this);
    this._m = matrix._m;
    this._2d = matrix._2d;
    return this;
  }
  translateSelf(x = 0, y = 0, z = 0) {
    return this._mul([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, Number(x), Number(y), Number(z), 1], z === 0);
  }
  scaleSelf(x = 1, y = x, z = 1, ox = 0, oy = 0, oz = 0) {
    return this.translateSelf(ox, oy, oz)
      ._mul([Number(x), 0, 0, 0, 0, Number(y), 0, 0, 0, 0, Number(z), 0, 0, 0, 0, 1], z === 1)
      .translateSelf(-ox, -oy, -oz);
  }
  scale3dSelf(scale = 1, ox = 0, oy = 0, oz = 0) {
    return this.scaleSelf(scale, scale, scale, ox, oy, oz);
  }
  rotateAxisAngleSelf(x = 0, y = 0, z = 0, angle = 0) {
    const length = Math.hypot(x, y, z);
    if (!length) return this;
    [x, y, z] = [x / length, y / length, z / length];
    const r = (angle * Math.PI) / 180,
      s = Math.sin(r),
      c = Math.cos(r),
      t = 1 - c;
    const m = [
      t * x * x + c,
      t * x * y + s * z,
      t * x * z - s * y,
      0,
      t * x * y - s * z,
      t * y * y + c,
      t * y * z + s * x,
      0,
      t * x * z + s * y,
      t * y * z - s * x,
      t * z * z + c,
      0,
      0,
      0,
      0,
      1
    ];
    return this._mul(m, flat2D(m));
  }
  rotateSelf(x = 0, y, z) {
    if (y === undefined && z === undefined) [x, y, z] = [0, 0, x];
    return this.rotateAxisAngleSelf(0, 0, 1, z ?? 0)
      .rotateAxisAngleSelf(0, 1, 0, y ?? 0)
      .rotateAxisAngleSelf(1, 0, 0, x);
  }
  skewXSelf(angle = 0) {
    return this.multiplySelf(new DOMMatrix([1, 0, Math.tan((angle * Math.PI) / 180), 1, 0, 0]));
  }
  skewYSelf(angle = 0) {
    return this.multiplySelf(new DOMMatrix([1, Math.tan((angle * Math.PI) / 180), 0, 1, 0, 0]));
  }
  invertSelf() {
    const m = this._m,
      out = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
      work = [...m];
    for (let col = 0; col < 4; col++) {
      let pivot = col;
      for (let row = col + 1; row < 4; row++)
        if (Math.abs(work[col * 4 + row]) > Math.abs(work[col * 4 + pivot])) pivot = row;
      const value = work[col * 4 + pivot];
      if (!value || !Number.isFinite(value)) {
        this._m = m.map(() => NaN);
        this._2d = false;
        return this;
      }
      for (const array of [work, out])
        for (let k = 0; k < 4; k++)
          [array[k * 4 + col], array[k * 4 + pivot]] = [array[k * 4 + pivot] / value, array[k * 4 + col]];
      for (let row = 0; row < 4; row++) {
        const factor = work[col * 4 + row];
        if (row !== col && factor)
          for (const array of [work, out])
            for (let k = 0; k < 4; k++) array[k * 4 + row] -= factor * array[k * 4 + col];
      }
    }
    this._m = out;
    return this;
  }
}
for (const [name, self] of [
  ['multiply', 'multiplySelf'],
  ['translate', 'translateSelf'],
  ['scale', 'scaleSelf'],
  ['scale3d', 'scale3dSelf'],
  ['rotate', 'rotateSelf'],
  ['rotateAxisAngle', 'rotateAxisAngleSelf'],
  ['skewX', 'skewXSelf'],
  ['skewY', 'skewYSelf'],
  ['inverse', 'invertSelf']
])
  DOMMatrixReadOnly.prototype[name] = function (...args) {
    return DOMMatrix.fromMatrix(this)[self](...args);
  };
for (const [i, name] of [...matrixFields.entries(), ...[...'abcdef'].map((name, i) => [plane[i], name])]) {
  Object.defineProperty(DOMMatrixReadOnly.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._m[i];
    }
  });
  Object.defineProperty(DOMMatrix.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._m[i];
    },
    set(value) {
      this._m[i] = +value;
      if (!plane.includes(i) && +value !== +(i % 5 === 0)) this._2d = false;
    }
  });
}
class DOMPointReadOnly {
  constructor(x = 0, y = 0, z = 0, w = 1) {
    this._p = [+x, +y, +z, +w];
  }
  static fromPoint(point = {}) {
    return new this(point.x, point.y, point.z, point.w);
  }
  matrixTransform(matrix) {
    return DOMMatrixReadOnly.fromMatrix(matrix).transformPoint(this);
  }
  toJSON() {
    const { x, y, z, w } = this;
    return { x, y, z, w };
  }
}
class DOMPoint extends DOMPointReadOnly {}
for (const [i, name] of ['x', 'y', 'z', 'w'].entries()) {
  Object.defineProperty(DOMPointReadOnly.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._p[i];
    }
  });
  Object.defineProperty(DOMPoint.prototype, name, {
    configurable: true,
    enumerable: true,
    get() {
      return this._p[i];
    },
    set(value) {
      this._p[i] = +value;
    }
  });
}
