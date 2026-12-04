const cssName = name => String(name).replace(/[A-Z]/g, c => '-' + c.toLowerCase());
const styleNames = new Map();
const styleName = name => {
  name = String(name);
  let css = styleNames.get(name);
  if (css !== undefined) return css;
  css = name.startsWith('--')
    ? name
    : name === 'cssFloat'
      ? 'float'
      : name
          .replace(/^(webkit|moz|ms)(?=[A-Z])/, '-$1')
          .replace(/^(Webkit|Moz|Ms)(?=[A-Z])/, prefix => '-' + prefix.toLowerCase())
          .replace(/[A-Z]/g, c => '-' + c.toLowerCase());
  if (styleNames.size < 4096) styleNames.set(name, css);
  return css;
};
let cssProperties = null;
const properties = () => (cssProperties ??= new Set(call('dom.properties')));
let cssAliases = null;
const cssProperty = name => properties().has(name) || name === 'float';
// Caches keep the entries of their last two generations, so a full cache does not drop the values in use.
const cache = () => {
  let now = new Map(),
    old = new Map();
  return {
    get(key) {
      let value = now.get(key);
      if (value === undefined && (value = old.get(key)) !== undefined) this.set(key, value);
      return value;
    },
    set(key, value) {
      if (now.size > 1023) {
        old = now;
        now = new Map();
      }
      now.set(key, value);
    }
  };
};
const declared = cache();
const declare = text => {
  let list = declared.get(text);
  if (!list) {
    const flat = /\S/.test(text) ? host('dom.declare', text) : [];
    list = [];
    for (let i = 0; i < flat.length; i += 3) {
      const at = list.findIndex(entry => entry[0] === flat[i]);
      if (at >= 0) {
        if (list[at][2] && !flat[i + 2]) continue;
        list.splice(at, 1);
      }
      list.push([flat[i], flat[i + 1], flat[i + 2]]);
    }
    list = [...list.filter(entry => !entry[2]), ...list.filter(entry => entry[2])];
    declared.set(text, list);
  }
  // Callers share the entries and never change them.
  return list.slice();
};
// A longhand value is valid when a value of the same shape was: the same text, with numbers of the same sign, unit
// and kind (0, 1, below 1, whole, fraction). Big unitless numbers keep their digits, as some properties have a limit.
// So scripts that write a new number in each frame don't parse each value.
const shapes = cache();
const shapeOf = value =>
  value.replace(/(^|[\s(,/])([+-]?)(\d*\.?\d+(?:e[+-]?\d+)?)([a-z%]*)/gi, (_, before, sign, digits, unit) => {
    const n = +digits;
    return (
      before +
      sign +
      (n === 0
        ? '\0z'
        : n === 1
          ? '\0o'
          : n < 1
            ? '\0p'
            : n >= 1000 && !unit
              ? digits
              : Number.isInteger(n)
                ? '\0i'
                : '\0f') +
      unit
    );
  });
const declareOne = (name, value, priority) => {
  const key = name + ':' + shapeOf(value) + '!' + priority;
  if (shapes.get(key)) return [[name, value, priority]];
  const list = declare(name + ':' + value + (priority ? ' !important' : ''));
  shapes.set(
    key,
    list.length === 1 && list[0][0] === name && list[0][1] === value && list[0][2] === priority
  );
  return list;
};
// Values keep the text as written and get Chrome's form only when read, so writes stay cheap.
const specifiedText = cache();
const specified = (name, value) => {
  if (
    name.startsWith('--') ||
    (/^[a-z-]*$/.test(value) && !/position|origin|family|counter|offset|overflow-clip/.test(name))
  )
    return value;
  const key = name + ':' + value;
  let text = specifiedText.get(key);
  if (text === undefined) specifiedText.set(key, (text = host('dom.specified', name, value)));
  return text;
};
const specifiedList = list => list.map(([name, value, priority]) => [name, specified(name, value), priority]);
let shorthands = null,
  shorthandsOf = null;
const resetLonghand =
  /^(animation)-(?:duration|timing-function|delay|iteration-count|direction|fill-mode|play-state|name|timeline|range-start|range-end)$|^(transition)-(?:property|duration|timing-function|delay|behavior)$/;
const timelineShorthand = /^(animation-range|scroll-timeline|view-timeline)$/;
// Like Chrome, `animation` writes its longhands when a timeline or range longhand comes after it.
const animationLonghands = list => {
  const at = list.findIndex(entry => entry[0] === 'animation');
  if (at < 0 || !list.slice(at + 1).some(entry => /^animation-(timeline|range)/.test(entry[0]))) return list;
  const items = layers(list[at][1]).map(item => layers(item, ' ')),
    parts = [
      'duration',
      'timing-function',
      'delay',
      'iteration-count',
      'direction',
      'fill-mode',
      'play-state',
      'name'
    ];
  const out = [
    ...list.slice(0, at),
    ...parts.map((part, i) => ['animation-' + part, items.map(item => item[i]).join(', '), list[at][2]]),
    ...[
      ['range-start', 'normal'],
      ['range-end', 'normal'],
      ['timeline', 'auto']
    ].map(([part, value]) => ['animation-' + part, value, list[at][2]]),
    ...list.slice(at + 1)
  ];
  return out.filter((entry, i) => out.findLastIndex(other => other[0] === entry[0]) === i);
};
const loadShorthands = () => {
  const names = [...properties()],
    flat = host('dom.declare', names.map((name, i) => `--i:${i};${name}:initial`).join(';'));
  shorthands = new Map();
  shorthandsOf = new Map();
  for (let i = 0, parts; i < flat.length; i += 3)
    if (flat[i] === '--i') shorthands.set(names[flat[i + 1]], (parts = []));
    else parts.push(flat[i]);
  for (const [name, parts] of shorthands)
    if (parts.length === 1 && parts[0] === name) shorthands.delete(name);
  // Never fold physical sides into a logical shorthand like `margin-block`: Rust maps it to physical sides.
  const folded = [...shorthands]
    .filter(([name, parts]) => {
      const side = /-(block|inline)/.exec(name)?.[0];
      return parts.length > 1 && (!side || parts[0].includes(side));
    })
    .sort((a, b) => b[1].length - a[1].length || a[0].length - b[0].length);
  for (const entry of folded)
    for (const part of entry[1]) {
      const list = shorthandsOf.get(part);
      if (list) list.push(entry);
      else shorthandsOf.set(part, [entry]);
    }
  return shorthands;
};
const layers = (value, separator = ',') => {
  const out = [];
  let depth = 0,
    start = 0;
  for (let i = 0; i < value.length; i++) {
    const c = value[i];
    if (c === '(') depth++;
    else if (c === ')') depth--;
    else if (c === separator && !depth) {
      out.push(value.slice(start, i).trim());
      start = i + 1;
    }
  }
  out.push(value.slice(start).trim());
  return out;
};
const shorthandValue = (name, values, parts) => {
  if (timelineShorthand.test(name)) {
    const lists = values.map(value => layers(value));
    return lists.some(list => list.length !== lists[0].length)
      ? ''
      : specified(name, lists[0].map((_, i) => lists.map(list => list[i]).join(' ')).join(', '));
  }
  if (name === 'position-try')
    return values[0] === 'normal' || values[0] === values[1] ? values[1] : values.join(' ');
  if (name === 'border-image')
    return values.every(value => value === values[0]) &&
      /^(inherit|initial|unset|revert|revert-layer)$/.test(values[0])
      ? values[0]
      : values.join() === 'none,100%,1,0,stretch'
        ? 'none'
        : `${values[0]} ${values[1]} / ${values[2]} / ${values[3]} ${values[4]}`;
  // `border` resets `border-image`, so it serializes only when that has its initial value.
  if (name === 'border' && parts.length === 17) {
    const image = values.splice(12);
    if (image.join() !== 'none,100%,1,0,stretch' && image.some(value => value !== values[0])) return '';
    parts = parts.slice(0, 12);
  }
  if (name === 'border-radius') {
    const axes = [0, 1].map(axis =>
      shorthandValue(
        'margin',
        values.map(value => {
          const both = layers(value, ' ');
          return both[axis] ?? both[0];
        }),
        ['margin-top']
      )
    );
    return axes[0] === axes[1] ? axes[0] : axes.join(' / ');
  }
  if (parts.length > 3 && parts.length % 3 === 0 && /-width$/.test(parts[0]) && /-style$/.test(parts[1])) {
    const first = values.slice(0, 3).join();
    for (let i = 3; i < values.length; i += 3) if (values.slice(i, i + 3).join() !== first) return '';
    return shorthandValue(name, values.slice(0, 3), parts.slice(0, 3));
  }
  if (parts.length === 3 && /-width$/.test(parts[0]) && /-style$/.test(parts[1])) {
    const kept = values.filter((value, index) => value !== ['medium', 'none', 'currentcolor'][index]);
    return (name === 'outline' ? kept.reverse() : kept).join(' ') || 'none';
  }
  if (values.length === 4 && /(^|-)top(-|$)/.test(parts[0])) {
    const [top, right, bottom, left] = values;
    return left !== right
      ? values.join(' ')
      : top !== bottom
        ? `${top} ${right} ${bottom}`
        : top !== right
          ? `${top} ${right}`
          : top;
  }
  if (name === 'font') {
    const [style, variant, weight, stretch, size, line, family] = values;
    return /^(normal|small-caps)$/.test(variant) && !/\d/.test(stretch)
      ? [style, variant, weight, stretch]
          .filter(value => value !== 'normal')
          .concat(size + (line === 'normal' ? '' : ' / ' + line), family)
          .join(' ')
      : '';
  }
  if (name === 'background') {
    const lists = values.slice(1).map(value => layers(value)),
      count = lists[0].length;
    if (values.length !== 8 || lists.some(list => list.length !== count)) return '';
    return lists[0]
      .map((_, i) => {
        const { image, position, size, repeat, clip, origin, attachment } = Object.fromEntries(
            parts.slice(1).map((part, j) => [part.slice(11), lists[j][i]])
          ),
          out = image === 'none' ? [] : [image];
        if (position !== '0% 0%' || size !== 'auto')
          out.push(size === 'auto' ? position : position + ' / ' + size);
        if (repeat !== 'repeat') out.push(repeat);
        if (attachment !== 'scroll') out.push(attachment);
        if (origin !== 'padding-box' || clip !== 'border-box')
          out.push(origin === clip ? origin : origin + ' ' + clip);
        if (i === count - 1 && values[0] !== 'transparent') out.push(values[0]);
        return out.join(' ') || 'none';
      })
      .join(', ');
  }
  if (name === 'container') return values[1] === 'normal' ? values[0] : values.join(' / ');
  if (name === 'flex') return values.join(' ');
  if (name === 'flex-flow')
    return values.filter((value, index) => value !== ['row', 'nowrap'][index]).join(' ') || 'row';
  // Like Chrome: position, image, type, without their initial values.
  if (name === 'list-style') {
    const [type, position, image] = values,
      kept = [position, image, type].filter((value, index) => value !== ['outside', 'none', 'disc'][index]);
    return kept.join(' ') || (image === 'none' && type === 'none' ? 'none' : type);
  }
  if (name === 'font-variant') return values.filter(value => value !== 'normal').join(' ') || 'normal';
  if (name === 'text-emphasis' && values[0] !== values[1])
    return values.filter(value => value !== 'initial').join(' ');
  if (name === 'text-decoration') {
    const kept = values.filter(
      (value, index) => index === 0 || !['solid', 'currentcolor', 'auto'].includes(value)
    );
    return (kept.length ? kept : values.slice(0, 1)).join(' ');
  }
  const grid = parts.every(part => /^grid-.*-(start|end)$/.test(part));
  if (/^grid(-template)?$/.test(name)) return '';
  if (values.length === 2 && !grid) return values[0] === values[1] ? values[0] : values.join(' ');
  const lists = values.map(value => layers(value)),
    count = lists[0].length;
  if (lists.some(list => list.length !== count)) return '';
  return lists[0]
    .map((_, i) =>
      lists
        .map(list => list[i])
        .reduce(
          (text, value, j) =>
            text +
            (grid ? ' / ' : /-size$/.test(parts[j]) && /-position$/.test(parts[j - 1]) ? ' / ' : ' ') +
            value
        )
    )
    .join(', ');
};
// Only the `-webkit-` name takes these.
const written = (name, value) =>
  name === 'mask-composite' && /clear|copy|source-|destination-|xor/.test(value) ? '-webkit-' + name : name;
// `keys` gets the name of each piece, or '' for a folded shorthand, then the piece.
const declarationText = (list, keys) => {
  const out = [],
    done = new Set();
  if (list.length > 1 && !shorthandsOf) loadShorthands();
  for (const [name, , priority] of list) {
    if (done.has(name)) continue;
    let text = '';
    for (const [shorthand, parts] of shorthandsOf?.get(name) ?? []) {
      if (parts.some(part => done.has(part))) continue;
      const entries = parts.map(part => list.findLast(entry => entry[0] === part));
      if (entries.some(entry => !entry || entry[2] !== priority)) continue;
      const merged = shorthandValue(
        shorthand,
        entries.map(entry => entry[1]),
        parts
      );
      if (!merged) continue;
      for (const part of parts) done.add(part);
      text = shorthand + ': ' + merged;
      break;
    }
    const key = text ? '' : name;
    if (!text) {
      done.add(name);
      const value = list.findLast(entry => entry[0] === name)[1];
      text = written(name, value) + ': ' + value;
    }
    const piece = text + (priority ? ' !important' : '') + ';';
    out.push(piece);
    if (keys) keys.push(key, piece);
  }
  return out.join(' ');
};
// The logical property group of a name and whether the name is logical, or null, as Chromium's groups.
const logicalGroups = new Map();
const logicalGroup = name => {
  let group = logicalGroups.get(name);
  if (group !== undefined) return group;
  group =
    /^(margin|padding|scroll-margin|scroll-padding|inset|border|overflow|overscroll-behavior|corner|min|max|contain-intrinsic)-|^(top|right|bottom|left|width|height|inline-size|block-size)$/.test(
      name
    )
      ? [
          name
            .replace(/^(min-|max-|contain-intrinsic-)?(width|height)$/, '$1inline-size')
            .replace(/^(top|right|bottom|left)$/, 'inset-$1')
            .replace(/(^|-)(top|right|bottom|left|inline|block|start|end|x|y)(?=-|$)/g, ''),
          /(^|-)(inline|block|start|end)(-|$)/.test(name)
        ]
      : null;
  if (logicalGroups.size < 4096) logicalGroups.set(name, group);
  return group;
};
const readOnly = () => {
  throw new DOMException('Computed styles are read-only', 'NoModificationAllowedError');
};
// As in Chrome, script focus shows the ring unless the last focus came from a press and no key went down since a press
// moved the focus.
let mouseFocus = false,
  hadKey = false,
  windowFocused = true,
  ring = false;
const showsRing = node =>
  !mouseFocus ||
  hadKey ||
  node.isContentEditable ||
  node.localName === 'textarea' ||
  (node.localName === 'input' &&
    !/^(button|submit|reset|checkbox|radio|range|color|file|image)$/i.test(node.getAttribute('type') ?? ''));
class CSSStyleDeclaration {
  constructor(owner) {
    this._owner = owner;
  }
  get _list() {
    return this._owner.read();
  }
  get length() {
    return this._owner.computed ? this._owner.names().length : this._list.length;
  }
  item(index) {
    return (this._owner.computed ? this._owner.names()[index] : this._list[index]?.[0]) ?? '';
  }
  get parentRule() {
    return this._owner.rule ?? null;
  }
  getPropertyValue(name) {
    name = String(name);
    if (!name.startsWith('--')) name = name.toLowerCase();
    if (name.startsWith('-webkit-') && (cssAliases ??= new Set(call('dom.aliases'))).has(name))
      name = name.slice(8);
    if (this._owner.computed) return this._owner.computed(name);
    const list = this._list,
      found = list.findLast(entry => entry[0] === name);
    // Like Chrome, `animation` has no value when a timeline or range longhand follows it.
    if (found && name === 'animation' && animationLonghands(list) !== list) return '';
    // `animation` and `transition` stay whole in the list, so their longhands come from the later declaration.
    const match = resetLonghand.exec(name),
      reset = match && (match[1] ?? match[2]),
      whole = reset && list.findLastIndex(entry => entry[0] === reset);
    if (reset && whole >= 0 && whole > list.lastIndexOf(found))
      return specified(name, host('dom.longhand', list[whole][1], name));
    if (found) return specified(name, found[1]);
    const parts = (shorthands ?? loadShorthands()).get(name),
      entries = parts?.map(part => list.findLast(entry => entry[0] === part));
    return entries && entries.every(entry => entry && entry[2] === entries[0][2])
      ? shorthandValue(
          name,
          entries.map(entry => specified(entry[0], entry[1])),
          parts
        )
      : '';
  }
  getPropertyPriority(name) {
    name = String(name);
    if (!name.startsWith('--')) name = name.toLowerCase();
    if (this._owner.computed) return '';
    const list = this._list,
      parts = (shorthands ?? loadShorthands()).get(name) ?? [name];
    return parts.every(part => list.findLast(entry => entry[0] === part)?.[2] === 'important')
      ? 'important'
      : '';
  }
  setProperty(name, value, priority = '') {
    const owner = this._owner;
    if (owner.computed) readOnly();
    name = String(name);
    if (!name.startsWith('--')) name = name.toLowerCase();
    value = value == null ? '' : String(value).trim();
    priority = String(priority ?? '').toLowerCase();
    if (value === '') {
      this.removeProperty(name);
      return;
    }
    if (priority && priority !== 'important') return;
    const added =
      owner.raw || name.startsWith('--')
        ? [[name, value, priority]]
        : declareOne(name, value, priority);
    if (!added.length) return;
    // As in Chrome, a set name keeps its place, unless a later name of its logical group maps the other way.
    const whole = added.find(entry => entry[0] === 'mask' || entry[0] === 'offset')?.[0];
    const resets = added.find(entry => entry[0] === 'animation' || entry[0] === 'transition');
    const next = owner
        .read()
        .filter(
          entry =>
            (!whole || !entry[0].startsWith(whole + '-') || entry[0] === 'mask-type') &&
            !(
              resets &&
              resetLonghand.exec(entry[0])?.slice(1).includes(resets[0]) &&
              (resets[2] || !entry[2])
            )
        ),
      end = [];
    for (const entry of added) {
      const i = next.findLastIndex(old => old[0] === entry[0]),
        group = i < 0 || entry[0].startsWith('--') ? null : logicalGroup(entry[0]);
      let moved = false;
      if (group)
        for (let j = i + 1; j < next.length && !moved; j++) {
          const other = next[j][0].startsWith('--') ? null : logicalGroup(next[j][0]);
          moved = !!other && other[0] === group[0] && other[1] !== group[1];
        }
      if (i >= 0 && !moved) next[i] = entry;
      else {
        if (i >= 0) next.splice(i, 1);
        end.push(entry);
      }
      // A shorthand and its later longhands can leave one name twice. The last one is the declaration.
      for (let j = i - 1; j >= 0; j--) if (next[j][0] === entry[0]) next.splice(j, 1);
    }
    // An unchanged value writes nothing, so it makes no mutation record.
    const list = owner.read();
    if (
      !end.length &&
      next.length === list.length &&
      next.every((entry, i) => entry === list[i] || entry.every((part, j) => part === list[i][j]))
    )
      return;
    owner.write(end.length ? next.concat(end) : next);
  }
  removeProperty(name) {
    if (this._owner.computed) readOnly();
    name = String(name);
    if (!name.startsWith('--')) name = name.toLowerCase();
    const old = this.getPropertyValue(name),
      parts = new Set((shorthands ?? loadShorthands()).get(name) ?? [name]),
      list = this._list,
      kept = list.filter(entry => !parts.has(entry[0]));
    if (kept.length !== list.length) this._owner.write(kept);
    return old;
  }
  *[Symbol.iterator]() {
    for (let i = 0, length = this.length; i < length; i++) yield this.item(i);
  }
  get cssText() {
    return this._owner.computed ? '' : declarationText(animationLonghands(specifiedList(this._list)));
  }
  set cssText(value) {
    if (this._owner.computed) readOnly();
    this._owner.write(
      this._owner.raw
        ? String(value)
            .split(';')
            .flatMap(part => {
              const colon = part.indexOf(':');
              return colon > 0 ? [[part.slice(0, colon).trim(), part.slice(colon + 1).trim(), '']] : [];
            })
        : declare(String(value))
    );
  }
}
const styleKey = key => typeof key === 'string' && !(key.charCodeAt(0) <= 57 && /^\d+$/.test(key));
const declaration = (owner, Type = CSSStyleDeclaration) =>
  new Proxy(new Type(owner), {
    get: (target, key) =>
      typeof key !== 'string' || key in target
        ? Reflect.get(target, key)
        : /^\d+$/.test(key)
          ? target.item(Number(key))
          : target.getPropertyValue(styleName(key)),
    set: (target, key, value) => {
      if (typeof key !== 'string' || key in target) return Reflect.set(target, key, value);
      if (styleKey(key)) target.setProperty(styleName(key), value);
      return true;
    },
    has: (target, key) =>
      key in target ||
      (typeof key === 'string' &&
        (styleKey(key) ? cssProperty(styleName(key)) : Number(key) < target.length)),
    ownKeys: target => {
      const names = [...properties()];
      return [
        ...new Set([
          ...Reflect.ownKeys(target),
          ...Array.from({ length: target.length }, (_, index) => String(index)),
          ...names,
          ...names.map(name =>
            name.replace(/^-(webkit|moz|ms)-/, '$1-').replace(/-([a-z])/g, (_, c) => c.toUpperCase())
          )
        ])
      ];
    },
    getOwnPropertyDescriptor: (target, key) =>
      Reflect.getOwnPropertyDescriptor(target, key) ??
      (typeof key === 'string' && (styleKey(key) ? cssProperty(styleName(key)) : Number(key) < target.length)
        ? {
            value: styleKey(key) ? target.getPropertyValue(styleName(key)) : target.item(Number(key)),
            writable: true,
            enumerable: true,
            configurable: true
          }
        : undefined)
  });
