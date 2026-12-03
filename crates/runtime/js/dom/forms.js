const inputTypes = new Set([
  'hidden',
  'text',
  'search',
  'tel',
  'url',
  'email',
  'password',
  'date',
  'month',
  'week',
  'time',
  'datetime-local',
  'number',
  'range',
  'color',
  'checkbox',
  'radio',
  'file',
  'submit',
  'image',
  'reset',
  'button'
]);
const selectable = node =>
  node instanceof HTMLTextAreaElement || /^(text|search|tel|url|password)$/.test(node.type);
const editable = node =>
  node instanceof HTMLTextAreaElement ||
  (node instanceof HTMLInputElement && /^(text|search|tel|url|email|password|number)$/.test(node.type));
const sanitize = (type, value) =>
  type === 'number'
    ? /^-?(\d+(\.\d+)?|\.\d+)([eE][-+]?\d+)?$/.test(value)
      ? value
      : ''
    : type === 'color'
      ? /^#[\da-f]{6}$/i.test(value)
        ? value.toLowerCase()
        : '#000000'
      : /^(text|search|tel|password|url|email)$/.test(type)
        ? ((value = value.replace(/[\r\n]/g, '')), type === 'url' || type === 'email' ? value.trim() : value)
        : /^(date|time|datetime-local|month|week)$/.test(type) && Number.isNaN(stepKinds[type][3](value))
          ? ''
          : type === 'datetime-local'
            ? value.replace(' ', 'T')
            : value;
const assign = (node, value) => {
  const old = node.value;
  setValue(node, value);
  if (value !== old) {
    node._start = node._end = value.length;
    node._direction = 'none';
    if (active === node) call('dom.selection', node._id, value.length, value.length);
  }
};
// The field shows the first file, which the value names, but the value is not stored.
const showFiles = node => {
  op(7, node._id, node.value, 0);
  revalidate(node);
};
const setValue = (node, value) => {
  node._value = value;
  op(7, node._id, value, 0);
  const length = value.length;
  node._start = Math.min(node._start ?? 0, length);
  node._end = Math.min(node._end ?? 0, length);
  revalidate(node);
};
const rangeBounds = node => {
  const number = name => {
      const value = parseFloat(node.getAttribute(name));
      return Number.isFinite(value) ? value : null;
    },
    min = number('min') ?? 0,
    step = number('step');
  return [
    min,
    Math.max(min, number('max') ?? 100),
    node.getAttribute('step')?.trim().toLowerCase() === 'any' ? 0 : step > 0 ? step : 1
  ];
};
const rangeValue = (node, raw) => {
  const [min, max, step] = rangeBounds(node),
    text = String(raw ?? '');
  let value = floatText.test(text) ? Number(text) : NaN;
  if (!Number.isFinite(value)) value = (min + max) / 2;
  else if (!step && value >= min && value <= max) return decimalText(text);
  value = Math.min(max, Math.max(min, value));
  if (step) {
    let n = Math.round((value - min) / step);
    if (min + n * step > max) n--;
    value = +(min + n * step).toPrecision(15);
  }
  return decimalText(String(value));
};
// Like Chrome's Decimal: keeps 18 digits of a valid float, and writes fractions with 15 digits at most.
const floatText = /^-?(\d+(\.\d+)?|\.\d+)([eE][-+]?\d+)?$/;
const decimalText = text => {
  const [, sign, whole, fraction = '', e = 0] = /^(-?)(\d*)(?:\.(\d*))?(?:e([-+]?\d+))?$/i.exec(text),
    int = whole.replace(/^0+/, '');
  let exp = +e,
    digits = int.length >= 18 ? int.slice(0, 18) : int + fraction.slice(0, 18 - int.length);
  exp += int.length >= 18 ? int.length - 18 : int.length - digits.length;
  digits = digits.replace(/^0+/, '');
  if (exp < 0) {
    if (digits.length > 15) {
      const up = digits[15] >= '5';
      exp += digits.length - 15;
      digits = digits.slice(0, 15);
      if (up) digits = String(BigInt(digits) + 1n);
    }
    while (exp < 0 && digits.length > 1 && digits.endsWith('0')) {
      digits = digits.slice(0, -1);
      exp++;
    }
  }
  if (!digits) return '0';
  const adjusted = exp + digits.length - 1;
  if (exp <= 0 && adjusted >= -6)
    return (
      sign +
      (!exp
        ? digits
        : adjusted >= 0
          ? digits.slice(0, adjusted + 1) + '.' + digits.slice(adjusted + 1)
          : '0.' + '0'.repeat(-adjusted - 1) + digits)
    );
  const mantissa = digits.replace(/0+$/, '');
  return (
    sign +
    digits[0] +
    (mantissa.length > 1 ? '.' + mantissa.slice(1) : '') +
    (adjusted ? (adjusted < 0 ? 'e' : 'e+') + adjusted : '')
  );
};
// [scale of `step`, default step, default step base, parse, format, is a date]. Dates count ms since the epoch, months count months.
const pad = (n, size = 2) => String(n).padStart(size, '0'),
  dayOf = text => /^(\d{4,})-(\d\d)-(\d\d)$/.exec(text),
  timeOf = text => /^(\d\d):(\d\d)(?::(\d\d)(?:\.(\d{1,3}))?)?$/.exec(text);
// `Date.UTC()` takes the years 0 to 99 as 1900 to 1999.
const utc = (year, month, day) => new Date(0).setUTCFullYear(year, month, day);
const day = text => {
  const m = dayOf(text);
  if (!m || !+m[1]) return NaN;
  const value = utc(+m[1], m[2] - 1, +m[3]);
  return new Date(value).getUTCDate() === +m[3] && m[2] > 0 && m[2] <= 12 ? value : NaN;
};
const clock = text => {
  const m = timeOf(text);
  return m && m[1] < 24 && m[2] < 60 && (m[3] ?? 0) < 60
    ? ((m[1] * 60 + +m[2]) * 60 + +(m[3] ?? 0)) * 1000 + +(m[4] ?? '0').padEnd(3, '0')
    : NaN;
};
const dayText = value => {
  const d = new Date(value);
  return pad(d.getUTCFullYear(), 4) + '-' + pad(d.getUTCMonth() + 1) + '-' + pad(d.getUTCDate());
};
const clockText = value => {
  const d = new Date(value),
    s = d.getUTCSeconds(),
    ms = d.getUTCMilliseconds();
  return (
    pad(d.getUTCHours()) +
    ':' +
    pad(d.getUTCMinutes()) +
    (s || ms ? ':' + pad(s) + (ms ? '.' + pad(ms, 3) : '') : '')
  );
};
const weekStart = year => {
  const jan4 = utc(year, 0, 4);
  return jan4 - ((new Date(jan4).getUTCDay() + 6) % 7) * 864e5;
};
const numberOf = text => (text === '' ? NaN : Number(text));
const stepKinds = {
  number: [1, 1, 0, numberOf, String],
  range: [1, 1, 0, numberOf, String],
  date: [864e5, 1, 0, day, dayText, true],
  time: [1000, 60, 0, clock, clockText, true],
  'datetime-local': [
    1000,
    60,
    0,
    text => {
      const [date, time] = text.split(/[T ]/);
      return time === undefined ? NaN : day(date) + clock(time);
    },
    value => dayText(value) + 'T' + clockText(value)
  ],
  month: [
    1,
    1,
    0,
    text => {
      const m = /^(\d{4,})-(\d\d)$/.exec(text);
      return m && +m[1] && m[2] > 0 && m[2] <= 12 ? (m[1] - 1970) * 12 + (m[2] - 1) : NaN;
    },
    value => pad(1970 + Math.floor(value / 12), 4) + '-' + pad((value % 12) + 1),
    true
  ],
  week: [
    6048e5,
    1,
    -2592e5,
    text => {
      const m = /^(\d{4,})-W(\d\d)$/.exec(text);
      if (!m || !+m[1] || !+m[2]) return NaN;
      const value = weekStart(+m[1]) + (m[2] - 1) * 6048e5;
      return value < weekStart(+m[1] + 1) ? value : NaN;
    },
    value => {
      const year = new Date(value + 3 * 864e5).getUTCFullYear();
      return pad(year, 4) + '-W' + pad((value - weekStart(year)) / 6048e5 + 1);
    },
    true
  ]
};
const stepBy = (node, n) => {
  const kind = stepKinds[node.type],
    attr = node.getAttribute('step');
  if (!kind || attr?.trim().toLowerCase() === 'any')
    throw new DOMException('This input cannot step', 'InvalidStateError');
  const [scale, fallback, origin, parse] = kind,
    step = (parseFloat(attr) > 0 ? parseFloat(attr) : fallback) * scale,
    min = parse(node.getAttribute('min') ?? ''),
    max = parse(node.getAttribute('max') ?? ''),
    start = parse(node.getAttribute('value') ?? '');
  const base = Number.isNaN(min) ? (Number.isNaN(start) ? origin : start) : min,
    value = Number.isNaN(node.valueAsNumber) ? 0 : node.valueAsNumber,
    at = (value - base) / step;
  let next =
    base + (Number.isInteger(at) ? at + n : n > 0 ? Math.ceil(at) + n - 1 : Math.floor(at) + n + 1) * step;
  if (next < min) next = base + Math.ceil((min - base) / step) * step;
  if (next > max) next = base + Math.floor((max - base) / step) * step;
  node.valueAsNumber = +next.toPrecision(15);
};
const setRange = (node, raw) => {
  const value = rangeValue(node, raw);
  if (value !== node.value) {
    setValue(node, value);
    dispatch(node, trusted(new Event('input', { bubbles: true, composed: true })));
  }
};
const formState = (node, bits) => {
  if (node._bits !== bits) {
    node._bits = bits;
    op(8, node._id, bits);
  }
};
// User edits must change internal state, not value or checked properties: frameworks intercept those
// properties to detect script writes.
const setChecked = (node, value) => {
  node._checked = value;
  formState(node, (node._bits & ~3) | (value ? 3 : 2));
  const members = node.type === 'radio' ? group(node) : undefined;
  if (value && members)
    for (const other of members)
      if (other !== node && (other._checked ?? other.hasAttribute('checked'))) {
        other._checked = false;
        formState(other, (other._bits & ~3) | 2);
      }
  revalidate(node, members);
};
// Text and bulk changes below a required select can change its validity.
let requiredSelects = false;
const optionsChanged = rec => {
  while (rec && rec.tag !== 'select') rec = rec.up;
  if (rec) revalidate(of(rec));
};
const listed = /^(button|fieldset|input|object|output|select|textarea)$/;
const candidate = node =>
  !disabled(node) &&
  !node.hasAttribute('readonly') &&
  !node._m.up?.tag?.startsWith('datalist') &&
  (node.localName === 'input'
    ? !/^(hidden|reset|button|image)$/.test(node.type)
    : node.localName === 'button'
      ? node.type === 'submit'
      : /^(select|textarea)$/.test(node.localName));
const emailPattern =
  /^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$/;
// Rust matches `:valid` and `:invalid` with bit 128, so only controls that can fail a constraint are validated.
const limited = (attrs, node) =>
  node?._bits & 128 ||
  node?._custom ||
  attrs.list.some(
    (name, i) =>
      !(i & 1) &&
      (/^(required|pattern|min|max|step|maxlength|minlength)$/.test(name) ||
        (name === 'type' && /^(email|url|number)$/i.test(attrs.list[i + 1])))
  );
const revalidate = (node, members) => {
  if (!node || !/^(input|select|textarea|button)$/.test(node.localName)) return;
  const radio = node.type === 'radio';
  members = radio ? (members ?? group(node)) : [node];
  requiredSelects ||= node.localName === 'select' && node._m.attrs.has('required');
  if (members.some(other => limited(other._m.attrs, other)))
    for (const other of members)
      formState(
        other,
        validity(other, radio ? members : undefined).valid ? other._bits & ~128 : other._bits | 128
      );
};
class ValidityState {}
for (const name of [
  'valueMissing',
  'typeMismatch',
  'patternMismatch',
  'tooLong',
  'tooShort',
  'rangeUnderflow',
  'rangeOverflow',
  'stepMismatch',
  'badInput',
  'customError',
  'valid'
])
  Object.defineProperty(ValidityState.prototype, name, {
    get() {
      return this['_' + name];
    },
    enumerable: true
  });
const messages = {
  valueMissing: 'Please fill out this field.',
  typeMismatch: 'Please enter a valid value.',
  patternMismatch: 'Please match the requested format.',
  tooLong: 'Please shorten this text.',
  tooShort: 'Please lengthen this text.',
  rangeUnderflow: 'Value is too low.',
  rangeOverflow: 'Value is too high.',
  stepMismatch: 'Please enter a valid value.',
  badInput: 'Please enter a number.'
};
const validity = (node, members) => {
  const flags = {
    valueMissing: false,
    typeMismatch: false,
    patternMismatch: false,
    tooLong: false,
    tooShort: false,
    rangeUnderflow: false,
    rangeOverflow: false,
    stepMismatch: false,
    badInput: false,
    customError: !!node._custom
  };
  const tag = node.localName,
    type = node.type,
    required = node.hasAttribute('required');
  if (tag === 'select')
    flags.valueMissing =
      required &&
      !selectedness(node, true).some(
        option =>
          option._current &&
          (option.value !== '' ||
            option.index !== 0 ||
            option._m.up.tag !== 'select' ||
            node.multiple ||
            node.size > 1)
      );
  else if (type === 'checkbox') flags.valueMissing = required && !node.checked;
  else if (type === 'radio') {
    members ??= group(node);
    flags.valueMissing =
      members.some(radio => radio.hasAttribute('required')) && !members.some(radio => radio.checked);
  } else if (
    tag === 'textarea' ||
    (tag === 'input' && !/^(hidden|submit|image|reset|button|file)$/.test(type))
  ) {
    const value = node.value,
      length = value.length,
      attr = name => node.getAttribute(name);
    flags.valueMissing = required && !value;
    if (value) {
      if (type === 'email')
        flags.typeMismatch = !(node.hasAttribute('multiple') ? value.split(',') : [value]).every(part =>
          emailPattern.test(part.trim())
        );
      if (type === 'url') flags.typeMismatch = !URL.canParse(value);
      if (attr('pattern') !== null && tag === 'input')
        try {
          flags.patternMismatch = !(
            node.hasAttribute('multiple') && type === 'email' ? value.split(',') : [value]
          ).every(part => new RegExp('^(?:' + attr('pattern') + ')$', 'v').test(part));
        } catch {}
      if (node._edited !== undefined && attr('maxlength') !== null)
        flags.tooLong = length > Number(attr('maxlength'));
      if (node._edited !== undefined && attr('minlength') !== null)
        flags.tooShort = length < Number(attr('minlength'));
      if (type === 'number' || type === 'range') {
        const number = Number(value),
          min = parseFloat(attr('min')),
          max = parseFloat(attr('max')),
          step = attr('step') === 'any' ? NaN : parseFloat(attr('step') ?? '1');
        flags.badInput = Number.isNaN(number);
        if (!flags.badInput) {
          flags.rangeUnderflow = number < min;
          flags.rangeOverflow = number > max;
          flags.stepMismatch =
            step > 0 &&
            Math.abs(
              Math.round((number - (Number.isNaN(min) ? 0 : min)) / step) * step -
                (number - (Number.isNaN(min) ? 0 : min))
            ) > 1e-7;
        }
      }
    }
  }
  const state = Object.create(ValidityState.prototype);
  for (const [name, value] of Object.entries(flags)) state['_' + name] = value;
  state._valid = !Object.values(flags).includes(true);
  return state;
};
const formOf = (node, top) => {
  const id = node.getAttribute('form');
  if (id !== null) {
    const form = !top && id && node.getRootNode().getElementById?.(id);
    return form?.localName === 'form' ? form : null;
  }
  for (let rec = node._m; rec && rec.tag[0] !== '#'; rec = rec === top ? null : rec.up)
    if (rec.tag === 'form') return of(rec);
  return null;
};
class CustomStateSet extends Set {
  _send() {
    if (this._node) op(11, this._node._id, [...this].join('\0'));
  }
  add(state) {
    super.add(String(state));
    this._send();
  }
  delete(state) {
    const found = super.delete(String(state));
    if (found) this._send();
    return found;
  }
  clear() {
    super.clear();
    this._send();
  }
}
class ElementInternals {
  constructor(node) {
    this._node = node;
    this._value = null;
    this._flags = {};
    this._message = '';
  }
  get states() {
    if (!this._states) {
      this._states = new CustomStateSet();
      this._states._node = this._node;
    }
    return this._states;
  }
  get shadowRoot() {
    return this._node._shadow ?? null;
  }
  get form() {
    return formOf(face(this)._node);
  }
  get labels() {
    return Object.getOwnPropertyDescriptor(constraints, 'labels').get.call(face(this)._node);
  }
  get willValidate() {
    const node = face(this)._node;
    return !disabled(node) && !node.hasAttribute('readonly') && !node._m.up?.tag.startsWith('datalist');
  }
  get validity() {
    const state = Object.create(ValidityState.prototype),
      flags = face(this)._flags;
    for (const name of Object.keys(messages)) state['_' + name] = !!flags[name];
    state._customError = !!flags.customError;
    state._valid = !(this._node._bits & 128);
    return state;
  }
  get validationMessage() {
    return face(this)._message;
  }
  setFormValue(value) {
    face(this)._value = value;
  }
  setValidity(flags = {}, message = '') {
    const invalid = !!flags.customError || Object.keys(messages).some(name => flags[name]);
    if (invalid && !message) throw new TypeError('An invalid state needs a message');
    face(this)._flags = { ...flags };
    this._message = invalid ? String(message) : '';
    flag(this._node, 128, invalid);
  }
  checkValidity() {
    if (!this.willValidate || this.validity.valid) return true;
    dispatch(this._node, new Event('invalid', { cancelable: true }));
    return false;
  }
  reportValidity() {
    if (this.checkValidity()) return true;
    this._node.focus();
    return false;
  }
}
const face = internals => {
  if (!internals._node._face)
    throw new DOMException('The element is not form-associated', 'NotSupportedError');
  return internals;
};
const constraints = {
  get willValidate() {
    return candidate(this);
  },
  get validity() {
    return validity(this);
  },
  get validationMessage() {
    if (!candidate(this)) return '';
    const state = validity(this);
    return state.customError
      ? this._custom
      : (Object.keys(messages)
          .map(name => state[name] && messages[name])
          .find(Boolean) ?? '');
  },
  setCustomValidity(message) {
    this._custom = String(message);
    revalidate(this);
  },
  checkValidity() {
    if (!candidate(this) || validity(this).valid) return true;
    dispatch(this, new Event('invalid', { cancelable: true }));
    return false;
  },
  reportValidity() {
    if (this.checkValidity()) return true;
    this.focus();
    return false;
  },
  get form() {
    return formOf(this);
  },
  get labels() {
    if (this.type === 'hidden') return null;
    return live(
      this,
      'labels',
      NodeList,
      () => {
        const result = [],
          root = this.getRootNode(),
          id = this.getAttribute('id');
        if (id && root.querySelectorAll)
          for (const label of root.querySelectorAll('label[for=' + quote(id) + ']'))
            if (labelControl(label) === this) result.push(label);
        for (let rec = this._m.up; rec; rec = rec.up)
          if (rec.tag === 'label' && !rec.attrs.has('for') && labelControl(of(rec)) === this)
            result.push(of(rec));
        return result.sort((a, b) => (a.compareDocumentPosition(b) & 4 ? -1 : 1));
      },
      {
        tags: ['label', 'button', 'input', 'meter', 'output', 'progress', 'select', 'textarea'],
        attrs: ['for', 'id', 'type']
      }
    );
  },
  get name() {
    return this.getAttribute('name') ?? '';
  },
  set name(value) {
    this.setAttribute('name', value);
  }
};
class HTMLInputElement extends HTMLElement {
  get type() {
    const type = (this.getAttribute('type') ?? '').toLowerCase();
    return inputTypes.has(type) ? type : 'text';
  }
  set type(value) {
    this.setAttribute('type', value);
  }
  get value() {
    const type = this.type;
    return /^(hidden|submit|image|reset|button)$/.test(type)
      ? (this.getAttribute('value') ?? '')
      : type === 'checkbox' || type === 'radio'
        ? (this.getAttribute('value') ?? 'on')
        : type === 'file'
          ? this._files?.length
            ? 'C:\\fakepath\\' + this._files[0].name
            : ''
          : type === 'range'
            ? rangeValue(this, this._value ?? this.getAttribute('value'))
            : (this._value ?? sanitize(type, this.getAttribute('value') ?? ''));
  }
  set value(value) {
    value = String(value ?? '');
    if (/^(hidden|submit|image|reset|button|checkbox|radio)$/.test(this.type))
      this.setAttribute('value', value);
    else if (this.type !== 'file' || !value) {
      if (!value && this._files) setFiles(this._files, []);
      assign(this, sanitize(this.type, value));
    }
  }
  get defaultValue() {
    return this.getAttribute('value') ?? '';
  }
  set defaultValue(value) {
    this.setAttribute('value', value);
  }
  get checked() {
    return this._checked ?? this.hasAttribute('checked');
  }
  set checked(value) {
    setChecked(this, !!value);
    this._dirty = true;
  }
  get defaultChecked() {
    return this.hasAttribute('checked');
  }
  set defaultChecked(value) {
    this.toggleAttribute('checked', !!value);
  }
  get indeterminate() {
    return !!(this._bits & 64);
  }
  set indeterminate(value) {
    flag(this, 64, !!value);
  }
  get valueAsNumber() {
    const kind = stepKinds[this.type];
    return kind ? kind[3](this.value) : NaN;
  }
  set valueAsNumber(value) {
    const kind = stepKinds[this.type];
    if (!kind) throw new DOMException('This input has no number value', 'InvalidStateError');
    value = Number(value);
    if (!Number.isFinite(value) && !Number.isNaN(value)) throw new TypeError('The value is not finite');
    this.value = Number.isNaN(value) ? '' : kind[4](value);
  }
  get valueAsDate() {
    const kind = stepKinds[this.type],
      value = kind?.[5] ? this.valueAsNumber : NaN;
    return Number.isNaN(value)
      ? null
      : new Date(this.type === 'month' ? Date.UTC(1970 + Math.floor(value / 12), value % 12) : value);
  }
  set valueAsDate(date) {
    if (!stepKinds[this.type]?.[5])
      throw new DOMException('This input has no date value', 'InvalidStateError');
    if (date !== null && !(date instanceof Date)) throw new TypeError('Expected a Date');
    const time = date?.getTime() ?? NaN;
    this.valueAsNumber =
      this.type === 'month' && !Number.isNaN(time)
        ? (date.getUTCFullYear() - 1970) * 12 + date.getUTCMonth()
        : time;
  }
  stepUp(n = 1) {
    stepBy(this, n);
  }
  stepDown(n = 1) {
    stepBy(this, -n);
  }
  get files() {
    return this.type === 'file' ? (this._files ??= fileList()) : null;
  }
  set files(value) {
    if (value == null) return;
    if (!(value instanceof FileList))
      throw new TypeError(
        "Failed to set the 'files' property on 'HTMLInputElement': The provided value is not of type 'FileList'."
      );
    if (this.type === 'file') {
      this._files = value;
      showFiles(this);
    }
  }
  get list() {
    const id = this.getAttribute('list');
    return id ? document.getElementById(id) : null;
  }
  // Like Chrome, the selection API works only on text fields. Editing code uses the fields, as number and email
  // inputs keep a selection too.
  get selectionStart() {
    return selectable(this) ? (this._start ?? 0) : null;
  }
  set selectionStart(value) {
    this.setSelectionRange(value, Math.max(value, this.selectionEnd));
  }
  get selectionEnd() {
    return selectable(this) ? (this._end ?? 0) : null;
  }
  set selectionEnd(value) {
    this.setSelectionRange(Math.min(value, this.selectionStart), value);
  }
  get selectionDirection() {
    return selectable(this) ? (this._direction ?? 'none') : null;
  }
  set selectionDirection(value) {
    this.setSelectionRange(this.selectionStart, this.selectionEnd, value);
  }
  setSelectionRange(start, end, direction = 'none', user = false) {
    if (!user && !selectable(this))
      throw new DOMException(
        `The input element's type ('${this.type}') does not support selection.`,
        'InvalidStateError'
      );
    const length = this.value.length;
    end = Math.min(Number(end) >>> 0, length);
    start = Math.min(Number(start) >>> 0, end);
    direction = ['forward', 'backward'].includes(direction) ? direction : 'none';
    const changed =
      start !== (this._start ?? 0) || end !== (this._end ?? 0) || direction !== (this._direction ?? 'none');
    this._start = start;
    this._end = end;
    this._direction = direction;
    if (active === this) call('dom.selection', this._id, start, end);
    // Selections by the user fire `select` only when they select text, as in Chrome.
    if (changed) {
      selectionChanged(this);
      if (!user || start !== end) setTimeout(() => dispatch(this, new Event('select', { bubbles: true })), 0);
    }
  }
  // Chromium and WebKit focus the field in `select()`; editors rely on it to move typing into the field.
  select() {
    this.focus();
    if (editable(this)) this.setSelectionRange(0, this.value.length, 'none', !selectable(this));
  }
  setRangeText(text, start = this.selectionStart, end = this.selectionEnd, mode = 'preserve') {
    if (!selectable(this))
      throw new DOMException(
        `The input element's type ('${this.type}') does not support selection.`,
        'InvalidStateError'
      );
    text = String(text);
    start = Number(start) >>> 0;
    end = Number(end) >>> 0;
    if (start > end) throw new DOMException('Invalid replacement range', 'IndexSizeError');
    if (!['select', 'start', 'end', 'preserve'].includes(mode)) throw new TypeError('Invalid selection mode');
    const value = this.value,
      oldStart = this._start ?? 0,
      oldEnd = this._end ?? 0;
    start = Math.min(start, value.length);
    end = Math.min(end, value.length);
    this.value = value.slice(0, start) + text + value.slice(end);
    const after = start + text.length,
      delta = text.length - (end - start);
    this.setSelectionRange(
      mode === 'select' || mode === 'start'
        ? start
        : mode === 'end'
          ? after
          : oldStart > end
            ? oldStart + delta
            : oldStart > start
              ? start
              : oldStart,
      mode === 'select' || mode === 'end'
        ? after
        : mode === 'start'
          ? start
          : oldEnd > end
            ? oldEnd + delta
            : oldEnd > start
              ? after
              : oldEnd
    );
  }
}
class HTMLTextAreaElement extends HTMLElement {
  get type() {
    return 'textarea';
  }
  get value() {
    return this._value ?? this.textContent.replace(/\r\n?/g, '\n');
  }
  set value(value) {
    assign(this, String(value ?? '').replace(/\r\n?/g, '\n'));
  }
  get defaultValue() {
    return this.textContent;
  }
  set defaultValue(value) {
    this.textContent = value;
  }
  get textLength() {
    return this.value.length;
  }
}
for (const name of [
  'selectionStart',
  'selectionEnd',
  'selectionDirection',
  'setSelectionRange',
  'select',
  'setRangeText'
])
  Object.defineProperty(
    HTMLTextAreaElement.prototype,
    name,
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, name)
  );
for (const attr of ['accept', 'alt', 'autocomplete', 'max', 'min', 'pattern', 'step'])
  Object.defineProperty(HTMLInputElement.prototype, attr, {
    get() {
      return this.getAttribute(attr) ?? '';
    },
    set(value) {
      this.setAttribute(attr, value);
    }
  });
// Cached by `version`, which every tree and attribute change bumps. Never mutate the result.
const options = select => {
  if (select._optionsAt === version) return select._options;
  const result = [];
  for (const kid of select._m.kids) {
    if (kid.tag === 'option') result.push(of(kid));
    else if (kid.tag === 'optgroup')
      for (const sub of kid.kids) if (sub.tag === 'option') result.push(of(sub));
  }
  select._optionsAt = version;
  return (select._options = result);
};
// Getters pass `cached`: every write of `_selected` or `_none` runs a full pass after it.
const selectedness = (select, cached) => {
  const list = options(select);
  if (cached && select._selectedAt === version) return list;
  if (select.multiple || select.size > 1)
    for (const option of list) option._current = option._selected ?? option.hasAttribute('selected');
  else {
    let chosen = null;
    for (const option of list) if (option._selected ?? option.hasAttribute('selected')) chosen = option;
    // Like browsers, the option picked when none is selected stays selected when options are added before it.
    if (
      !chosen &&
      !(select._none?.length === list.length && select._none.every((option, i) => option === list[i]))
    ) {
      chosen = list.find(option => !disabled(option)) ?? null;
      if (chosen) chosen._selected = true;
    }
    for (const option of list) option._current = option === chosen;
  }
  for (const option of list) formState(option, option._current ? 3 : 2);
  select._selectedAt = version;
  return list;
};
class HTMLOptionsCollection extends HTMLCollection {
  get selectedIndex() {
    return this[owner].selectedIndex;
  }
  set selectedIndex(value) {
    this[owner].selectedIndex = value;
  }
  add(element, before) {
    this[owner].add(element, before);
  }
  remove(index) {
    this[owner].remove(index);
  }
}
class LiveOptions extends Live {
  set(list, key, value) {
    const select = list[owner],
      i = tokenIndex(key);
    if (key === 'length') select.length = value;
    else if (i < 0) list[key] = value;
    else if (value === null) options(select)[i]?.remove();
    else {
      if (i > select.length) select.length = i;
      const old = options(select)[i];
      if (old) old.replaceWith(value);
      else select.append(value);
    }
    return true;
  }
}
class HTMLSelectElement extends HTMLElement {
  get type() {
    return this.multiple ? 'select-multiple' : 'select-one';
  }
  get options() {
    return live(
      this,
      'options',
      HTMLOptionsCollection,
      () => options(this),
      { root: this._m, tags: ['option', 'optgroup'] },
      first,
      LiveOptions
    );
  }
  get length() {
    return options(this).length;
  }
  set length(value) {
    const list = options(this);
    value >>>= 0;
    for (let i = list.length; i < value; i++) this.append(document.createElement('option'));
    for (const option of list.slice(value)) option.remove();
  }
  get size() {
    return Math.max(0, parseInt(this.getAttribute('size'), 10) || 0);
  }
  set size(value) {
    this.setAttribute('size', value >>> 0);
  }
  get selectedOptions() {
    return live(this, 'selectedOptions', HTMLCollection, () =>
      selectedness(this, true).filter(option => option._current)
    );
  }
  get selectedIndex() {
    return selectedness(this, true).findIndex(option => option._current);
  }
  set selectedIndex(value) {
    value = Number(value);
    const list = options(this);
    this._none = list[value] ? null : list;
    for (const [index, option] of list.entries()) option._selected = index === value;
    selectedness(this);
    revalidate(this);
  }
  get value() {
    return selectedness(this, true).find(option => option._current)?.value ?? '';
  }
  set value(value) {
    value = String(value);
    const list = options(this);
    let found = false;
    for (const option of list) option._selected = !found && option.value === value && (found = true);
    this._none = found ? null : list;
    selectedness(this);
    revalidate(this);
  }
  item(index) {
    return options(this)[index] ?? null;
  }
  showPicker() {
    if (!native) throw new DOMException('showPicker() needs a user gesture', 'NotAllowedError');
    openSelect(this);
  }
  namedItem(name) {
    return this.options.namedItem(name);
  }
  add(element, before = null) {
    const reference = typeof before === 'number' ? (options(this)[before] ?? null) : before;
    if (reference) reference.parentNode.insertBefore(element, reference);
    else this.append(element);
  }
  remove(index) {
    if (!arguments.length) super.remove();
    else options(this)[index]?.remove();
  }
}
class HTMLOptionElement extends HTMLElement {
  get select() {
    for (let rec = this._m.up, depth = 0; rec && depth < 2; rec = rec.up, depth++) {
      if (rec.tag === 'select') return of(rec);
      if (rec.tag !== 'optgroup') return null;
    }
    return null;
  }
  get value() {
    return this.getAttribute('value') ?? this.text;
  }
  set value(value) {
    this.setAttribute('value', value);
  }
  get text() {
    return this.textContent.replace(/[\t\n\f\r ]+/g, ' ').trim();
  }
  set text(value) {
    this.textContent = value;
  }
  get label() {
    return this.getAttribute('label') ?? this.text;
  }
  set label(value) {
    this.setAttribute('label', value);
  }
  get selected() {
    const select = this.select;
    if (select) selectedness(select, true);
    return this._current ?? this._selected ?? this.hasAttribute('selected');
  }
  set selected(value) {
    const select = this.select;
    this._selected = !!value;
    if (select) {
      if (value && !select.multiple)
        for (const option of options(select)) if (option !== this) option._selected = false;
      select._none = null;
      selectedness(select);
      revalidate(select);
    } else this._current = !!value;
  }
  get defaultSelected() {
    return this.hasAttribute('selected');
  }
  set defaultSelected(value) {
    this.toggleAttribute('selected', !!value);
  }
  get index() {
    const select = this.select;
    return select ? options(select).indexOf(this) : 0;
  }
  get form() {
    return this.select?.form ?? null;
  }
}
class HTMLOptGroupElement extends HTMLElement {
  get label() {
    return this.getAttribute('label') ?? '';
  }
  set label(value) {
    this.setAttribute('label', value);
  }
}
class HTMLButtonElement extends HTMLElement {
  get type() {
    const type = (this.getAttribute('type') ?? '').toLowerCase();
    return /^(submit|reset|button)$/.test(type)
      ? type
      : this.hasAttribute('commandfor')
        ? 'button'
        : 'submit';
  }
  set type(value) {
    this.setAttribute('type', value);
  }
  get value() {
    return this.getAttribute('value') ?? '';
  }
  set value(value) {
    this.setAttribute('value', value);
  }
}
class HTMLFieldSetElement extends HTMLElement {
  get elements() {
    return live(
      this,
      'elements',
      HTMLCollection,
      () => all(this._m, rec => listed.test(rec.tag) || associated(rec)),
      { root: this._m, tags: controlTags }
    );
  }
  get type() {
    return 'fieldset';
  }
}
class HTMLOutputElement extends HTMLElement {
  get value() {
    return this.textContent;
  }
  set value(value) {
    this.textContent = value;
  }
  get defaultValue() {
    return this._default ?? this.textContent;
  }
  set defaultValue(value) {
    this._default = String(value);
  }
  get type() {
    return 'output';
  }
}
for (const Type of [
  HTMLInputElement,
  HTMLTextAreaElement,
  HTMLSelectElement,
  HTMLButtonElement,
  HTMLFieldSetElement,
  HTMLOutputElement
])
  for (const [name, descriptor] of Object.entries(Object.getOwnPropertyDescriptors(constraints)))
    if (!Object.hasOwn(Type.prototype, name)) Object.defineProperty(Type.prototype, name, descriptor);
class HTMLFormControlsCollection extends HTMLCollection {
  namedItem(name) {
    return this[lookup](String(name)) ?? null;
  }
}
class RadioNodeList extends NodeList {
  get value() {
    return (this[raw] ?? this).find(node => node.type === 'radio' && node.checked)?.value ?? '';
  }
  set value(value) {
    const radio = (this[raw] ?? this).find(node => node.type === 'radio' && node.value === String(value));
    if (radio) radio.checked = true;
  }
}
const controlTags = ['button', 'fieldset', 'input', 'object', 'output', 'select', 'textarea', '-', 'form'];
const associated = rec => faces > 0 && !!definitions.get(rec.tag)?.formAssociated;
const controlsOf = form => {
  const id = form.getAttribute('id'),
    root = form.getRootNode(),
    control = rec =>
      listed.test(rec.tag)
        ? !(rec.tag === 'input' && rec.attrs.get('type')?.toLowerCase() === 'image') &&
          formOf(of(rec)) === form
        : associated(rec) && formOf(of(rec)) === form;
  const result = all(form._m, control),
    outside =
      id && root !== form
        ? all(root._m, rec => rec.attrs.get('form') === id && control(rec)).filter(
            node => !form.contains(node)
          )
        : [];
  if (outside.length) {
    result.push(...outside);
    result.sort((a, b) => (a.compareDocumentPosition(b) & 4 ? -1 : 1));
  }
  return result;
};
const submitForm = (form, submitter) => {
  if (form._submitting || !form.isConnected) return;
  for (const control of controlsOf(form))
    if (/^(input|select|textarea)$/.test(control.localName)) interacted(control);
  if (!form.noValidate && !submitter?.formNoValidate) {
    const invalid = controlsOf(form).filter(
      control => !((control._internals ?? control).checkValidity?.() ?? true)
    );
    if (invalid.length) {
      invalid[0].focus();
      return;
    }
  }
  form._submitting = true;
  let allowed;
  try {
    allowed = dispatch(form, new SubmitEvent('submit', { bubbles: true, cancelable: true, submitter }));
  } finally {
    form._submitting = false;
  }
  if (allowed && (submitter?.getAttribute('formmethod') ?? form.method) === 'dialog')
    form.closest('dialog')?.close(submitter?.value);
};
class HTMLFormElement extends HTMLElement {
  get elements() {
    return live(
      this,
      'elements',
      HTMLFormControlsCollection,
      () => controlsOf(this),
      { tags: controlTags, attrs: ['form', 'type', 'form id'] },
      name =>
        live(
          this,
          'named ' + name,
          RadioNodeList,
          () =>
            controlsOf(this).filter(
              ({ _m: { attrs } }) => attrs.get('id') === name || attrs.get('name') === name
            ),
          { tags: controlTags, attrs: ['form', 'type', 'form id', 'id', 'name'] },
          null
        )
    );
  }
  get length() {
    return controlsOf(this).length;
  }
  get name() {
    return this.getAttribute('name') ?? '';
  }
  set name(value) {
    this.setAttribute('name', value);
  }
  get method() {
    const value = (this.getAttribute('method') ?? '').toLowerCase();
    return value === 'post' || value === 'dialog' ? value : 'get';
  }
  set method(value) {
    this.setAttribute('method', value);
  }
  get action() {
    const value = this.getAttribute('action');
    return value ? resolved(value) : document.URL;
  }
  set action(value) {
    this.setAttribute('action', value);
  }
  get enctype() {
    const value = this.getAttribute('enctype')?.toLowerCase();
    return value === 'multipart/form-data' || value === 'text/plain'
      ? value
      : 'application/x-www-form-urlencoded';
  }
  set enctype(value) {
    this.setAttribute('enctype', value);
  }
  get encoding() {
    return this.enctype;
  }
  set encoding(value) {
    this.enctype = value;
  }
  get autocomplete() {
    return this.getAttribute('autocomplete')?.toLowerCase() === 'off' ? 'off' : 'on';
  }
  set autocomplete(value) {
    this.setAttribute('autocomplete', value);
  }
  get acceptCharset() {
    return this.getAttribute('accept-charset') ?? '';
  }
  set acceptCharset(value) {
    this.setAttribute('accept-charset', value);
  }
  get target() {
    return this.getAttribute('target') ?? '';
  }
  set target(value) {
    this.setAttribute('target', value);
  }
  submit() {
    if (this.method === 'dialog') this.closest('dialog')?.close();
  }
  requestSubmit(submitter = null) {
    if (
      submitter !== null &&
      (!(submitter instanceof HTMLElement) ||
        submitter.form !== this ||
        !(submitter.localName === 'button'
          ? submitter.type === 'submit'
          : /^(submit|image)$/.test(submitter.type)))
    )
      throw submitter?.form !== this
        ? new DOMException('The submitter is not owned by this form', 'NotFoundError')
        : new TypeError('The submitter is not a submit button');
    submitForm(this, submitter);
  }
  reset() {
    if (!dispatch(this, new Event('reset', { bubbles: true, cancelable: true }))) return;
    const radios = [];
    for (const control of controlsOf(this)) {
      if (control.localName === 'select') {
        for (const option of options(control)) option._selected = undefined;
        control._none = null;
        selectedness(control);
      } else if (control.localName === 'input' || control.localName === 'textarea') {
        const old = control.value;
        control._value = control._checked = control._edited = control._dirty = undefined;
        if (control._files) setFiles(control._files, []);
        op(7, control._id, '', 1);
        formState(control, control._bits & ~3);
        if (control.value !== old) {
          const end = (control._start = control._end = control.value.length);
          control._direction = 'none';
          if (active === control) call('dom.selection', control._id, end, end);
        }
        if (control.type === 'radio' && control.hasAttribute('checked')) setChecked(control, true);
      } else if (control.localName === 'output') control.textContent = control.defaultValue;
      else if (control._face) enqueue(control, ['formResetCallback']);
      flag(control, 256, false);
      if (control.localName === 'input' && control.type === 'radio') radios.push(control);
      else revalidate(control);
    }
    const done = new Set();
    for (const radio of radios)
      if (!done.has(radio)) {
        const members = group(radio);
        for (const member of members) done.add(member);
        revalidate(radio, members);
      }
  }
  checkValidity() {
    return controlsOf(this)
      .map(control => (control._internals ?? control).checkValidity?.() ?? true)
      .every(Boolean);
  }
  reportValidity() {
    const invalid = controlsOf(this).filter(
      control => !((control._internals ?? control).checkValidity?.() ?? true)
    );
    invalid[0]?.focus();
    return !invalid.length;
  }
  _entries(submitter, data) {
    if (this._building)
      throw new DOMException('The form is already building its entry list', 'InvalidStateError');
    for (const control of controlsOf(this)) {
      const tag = control.localName,
        type = control.type,
        name = control.getAttribute('name'),
        value = control._internals?._value;
      if (!listed.test(tag)) {
        if (value instanceof FormData) for (const [key, item] of value) data.append(key, item);
        else if (name && value != null && !control.matches(':disabled')) data.append(name, value);
        continue;
      }
      let inList = false;
      for (let rec = control._m.up; rec && !inList; rec = rec.up) inList = rec.tag === 'datalist';
      if (
        !name ||
        disabled(control) ||
        inList ||
        (tag === 'button' && control !== submitter) ||
        (tag === 'input' && /^(submit|image|reset|button)$/.test(type) && control !== submitter) ||
        (/^(checkbox|radio)$/.test(type) && !control.checked) ||
        tag === 'object' ||
        tag === 'output' ||
        tag === 'fieldset'
      )
        continue;
      if (tag === 'select') {
        for (const option of selectedness(control, true))
          if (option._current) data.append(name, option.value);
      } else if (type === 'file')
        for (const file of control.files.length
          ? control.files
          : [new File([], '', { type: 'application/octet-stream' })])
          data.append(name, file);
      else data.append(name, control.value);
    }
    this._building = true;
    try {
      dispatch(this, trusted(new FormDataEvent('formdata', { bubbles: true, formData: data })));
    } finally {
      this._building = false;
    }
  }
}
