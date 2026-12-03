class DocumentFragment extends Node {
  constructor(id, tag) {
    super(tag ? id : create('#fragment'), '#fragment');
  }
}
const ruleText = data => {
  // Like Chrome, rules inside a block go on their own lines, two spaces in.
  const block = list => '\n' + list.map(rule => ruleText(rule).replace(/^/gm, '  ') + '\n').join(''),
    declarations = list =>
      declarationText(
        specifiedList(
          declare(
            list
              .map(
                ([name, value, priority]) =>
                  `${written(name, value)}:${value}${priority ? ' !important' : ''}`
              )
              .join(';')
          )
        )
      );
  switch (data[0]) {
    case 'style': {
      const text = declarations(data[2]);
      return data[3].length
        ? `${data[1]} {${text && '\n  ' + text}${block(data[3])}}`
        : `${data[1]} { ${text}${text && ' '}}`;
    }
    case 'media':
      return `@media ${data[1].join(', ')} {${block(data[2])}}`;
    case 'supports':
      return `@supports ${data[1]} {${block(data[2])}}`;
    case 'layer':
      return `@layer ${data[1]} {${block(data[2])}}`;
    case 'layers':
      return `@layer ${data[1].join(', ')};`;
    case 'container':
      return `@container ${data[1]} {${block(data[2])}}`;
    case 'keyframes':
      return `@keyframes ${data[1]} { \n${data[2].map(frame => `  ${frame[0]} { ${declarations(frame[1])} }\n`).join('')}}`;
    case 'font-face':
      return `@font-face { ${declarationText(specifiedList(data[1]))} }`;
    case 'position-try': {
      const text = declarationText(specifiedList(data[2]));
      return `@position-try ${data[1]} { ${text}${text && ' '}}`;
    }
    case 'property':
      return `@property ${data[1]} { syntax: ${JSON.stringify(data[2])}; inherits: ${data[3]};${data[4] == null ? '' : ` initial-value: ${data[4]};`} }`;
    case 'import':
      return `@import url("${data[1]}");`;
    default:
      return data[1];
  }
};
class CSSRuleList extends List {}
class StyleSheetList extends List {}
class MediaList {
  constructor(read, write) {
    this._read = read;
    this._write = write;
  }
  get mediaText() {
    return this._read().join(', ');
  }
  set mediaText(value) {
    this._write?.(String(value));
  }
  get length() {
    return this._read().length;
  }
  item(index) {
    return this._read()[index] ?? null;
  }
  appendMedium(medium) {
    if (!this._read().includes(medium)) this.mediaText = [...this._read(), medium].join(', ');
  }
  deleteMedium(medium) {
    const list = this._read();
    if (!list.includes(medium)) throw new DOMException('Medium not found', 'NotFoundError');
    this.mediaText = list.filter(item => item !== medium).join(', ');
  }
  toString() {
    return this.mediaText;
  }
}
const mediaList = text =>
  text
    ? text
        .split(',')
        .map(item => item.trim())
        .filter(Boolean)
    : [];
class CSSRule {
  constructor(sheet, parent, data) {
    this._sheet = sheet;
    this._parent = parent;
    this._data = data;
  }
  get parentStyleSheet() {
    return this._sheet;
  }
  get parentRule() {
    return this._parent === this._sheet ? null : this._parent;
  }
  get type() {
    return (
      { style: 1, import: 3, media: 4, 'font-face': 5, keyframes: 7, keyframe: 8, supports: 12 }[
        this._data[0]
      ] ?? 0
    );
  }
  get cssText() {
    return ruleText(this._data);
  }
  set cssText(_) {}
  _path(...tail) {
    const index = this._parent.cssRules.indexOf(this);
    return index < 0
      ? null
      : this._parent === this._sheet
        ? [index, ...tail]
        : this._parent._path(index, ...tail);
  }
}
class CSSGroupingRule extends CSSRule {
  get _children() {
    return this._data[this._data[0] === 'style' ? 3 : 2];
  }
  get cssRules() {
    return (this._rules ??= CSSRuleList.from(this._children, data => makeRule(this._sheet, this, data)));
  }
  insertRule(rule, index = 0) {
    index = Number(index) >>> 0;
    if (index > this._children.length) throw new DOMException('Invalid rule index', 'IndexSizeError');
    const data = this._sheet._edit('insert', this._path(index), String(rule));
    this._children.splice(index, 0, data);
    this.cssRules.splice(index, 0, makeRule(this._sheet, this, data));
    return index;
  }
  deleteRule(index) {
    index = Number(index) >>> 0;
    if (index >= this._children.length) throw new DOMException('Invalid rule index', 'IndexSizeError');
    this._sheet._edit('delete', this._path(index));
    this._children.splice(index, 1);
    this.cssRules.splice(index, 1);
  }
}
class CSSStyleRule extends CSSGroupingRule {
  get selectorText() {
    return this._data[1];
  }
  set selectorText(value) {
    try {
      this._data[1] = this._sheet._edit('selector', this._path(), String(value));
    } catch {}
  }
  get style() {
    return (this._style ??= declaration({
      rule: this,
      read: () =>
        (this._list ??= declare(
          this._data[2]
            .map(([name, value, priority]) => `${name}:${value}${priority ? ' !important' : ''}`)
            .join(';')
        )),
      write: list => {
        this._list = list;
        this._data[2] = list;
        this._sheet._edit('style', this._path(), declarationText(list));
      }
    }));
  }
  set style(value) {
    this.style.cssText = value;
  }
}
class CSSMediaRule extends CSSGroupingRule {
  get media() {
    return (this._media ??= new MediaList(
      () => this._data[1],
      value => {
        this._sheet._edit('replace', this._path(), `@media ${value}{}`);
        this._data[1] = mediaList(value);
      }
    ));
  }
  get conditionText() {
    return this._data[1].join(', ');
  }
}
class CSSSupportsRule extends CSSGroupingRule {
  get conditionText() {
    return this._data[1];
  }
}
class CSSContainerRule extends CSSGroupingRule {
  get conditionText() {
    return this._data[1];
  }
  get containerQuery() {
    return this._data[1].replace(/^(?!not\b|\()[\w-]+\s+/, '');
  }
  get containerName() {
    return /^(?!not\b|\()([\w-]+)\s/.exec(this._data[1])?.[1] ?? '';
  }
}
class CSSLayerBlockRule extends CSSGroupingRule {
  get name() {
    return this._data[1];
  }
}
class CSSLayerStatementRule extends CSSRule {
  get nameList() {
    return Object.freeze(this._data[1].slice());
  }
}
class CSSKeyframeRule extends CSSRule {
  get keyText() {
    return this._data[0];
  }
  set keyText(value) {
    value = keyText(value);
    if (!/^(\d+|\d*\.\d+)%$/.test(value) || parseFloat(value) > 100)
      throw new DOMException('Invalid keyframe selector', 'SyntaxError');
    this._data[0] = parseFloat(value) + '%';
    this._parent._replace();
  }
  get type() {
    return 8;
  }
  get cssText() {
    return `${this._data[0]} { ${declarationText(this._data[1])} }`;
  }
  get style() {
    return (this._style ??= declaration({
      rule: this,
      raw: true,
      read: () => this._data[1],
      write: list => {
        this._data[1] = list;
        this._parent._replace();
      }
    }));
  }
}
const keyText = key =>
  String(key)
    .trim()
    .toLowerCase()
    .replace(/^from$/, '0%')
    .replace(/^to$/, '100%');
class CSSKeyframesRule extends CSSRule {
  get name() {
    return this._data[1];
  }
  set name(value) {
    const name = String(value);
    this._sheet._edit('replace', this._path(), ruleText(['keyframes', name, this._data[2]]));
    this._data[1] = name;
  }
  get cssRules() {
    return (this._rules ??= CSSRuleList.from(
      this._data[2],
      data => new CSSKeyframeRule(this._sheet, this, data)
    ));
  }
  _replace() {
    this._sheet._edit('replace', this._path(), ruleText(this._data));
  }
  get length() {
    return this.cssRules.length;
  }
  findRule(key) {
    key = keyText(key);
    return this.cssRules.findLast(rule => rule._data[0] === key) ?? null;
  }
  appendRule(text) {
    const frames = this._sheet._edit('keyframe', this._path(), String(text));
    for (const data of frames ?? []) {
      this._data[2].push(data);
      this.cssRules.push(new CSSKeyframeRule(this._sheet, this, data));
    }
  }
  deleteRule(key) {
    const rule = this.findRule(key);
    if (!rule) return;
    const index = this.cssRules.indexOf(rule);
    this._sheet._edit('keyframe-delete', this._path(), String(index));
    this._data[2].splice(index, 1);
    this.cssRules.splice(index, 1);
  }
}
class CSSFontFaceRule extends CSSRule {
  get style() {
    return (this._style ??= declaration({
      rule: this,
      raw: true,
      read: () => this._data[1],
      write: list => {
        this._data[1] = list;
        this._sheet._edit('style', this._path(), declarationText(list));
      }
    }));
  }
}
class CSSPositionTryDescriptors extends CSSStyleDeclaration {}
class CSSPositionTryRule extends CSSRule {
  get name() {
    return this._data[1];
  }
  get style() {
    return (this._style ??= declaration(
      {
        rule: this,
        read: () =>
          (this._list ??= declare(this._data[2].map(([name, value]) => `${name}:${value}`).join(';'))),
        write: list => {
          this._list = this._data[2] = list.filter(
            ([name, , priority]) => !priority && tryDescriptor.test(name)
          );
          this._sheet._edit('style', this._path(), declarationText(this._list));
        }
      },
      CSSPositionTryDescriptors
    ));
  }
}
const tryDescriptor =
  /^(top|right|bottom|left|inset.*|margin.*|(min-|max-)?(width|height|inline-size|block-size)|(align|justify|place)-self|position-(anchor|area))$/;
class CSSPropertyRule extends CSSRule {
  get name() {
    return this._data[1];
  }
  get syntax() {
    return this._data[2];
  }
  get inherits() {
    return this._data[3];
  }
  get initialValue() {
    return this._data[4] ?? null;
  }
}
class CSSImportRule extends CSSRule {
  get href() {
    return this._data[1];
  }
  get media() {
    return (this._media ??= new MediaList(() => []));
  }
  get styleSheet() {
    return null;
  }
  get layerName() {
    return null;
  }
  get supportsText() {
    return null;
  }
}
const ruleTypes = {
  style: CSSStyleRule,
  media: CSSMediaRule,
  supports: CSSSupportsRule,
  container: CSSContainerRule,
  layer: CSSLayerBlockRule,
  layers: CSSLayerStatementRule,
  keyframes: CSSKeyframesRule,
  'font-face': CSSFontFaceRule,
  property: CSSPropertyRule,
  'position-try': CSSPositionTryRule,
  import: CSSImportRule
};
const makeRule = (sheet, parent, data) => new (ruleTypes[data[0]] ?? CSSRule)(sheet, parent, data);
let sheetIds = 1;
class StyleSheet {
  get type() {
    return 'text/css';
  }
  get href() {
    return null;
  }
  get parentStyleSheet() {
    return null;
  }
  get ownerRule() {
    return null;
  }
  get ownerNode() {
    return this._node;
  }
  get title() {
    return this._node?.getAttribute('title') ?? null;
  }
  get media() {
    return (this._media ??= new MediaList(
      () => mediaList(this._node ? this._node.getAttribute('media') : this._mediaText),
      value => {
        if (this._node) this._node.setAttribute('media', value);
        else {
          this._mediaText = value;
          this._query = null;
          for (const root of this._owners) adopt(root);
        }
      }
    ));
  }
  get disabled() {
    return this._disabled;
  }
  set disabled(value) {
    value = !!value;
    if (value === this._disabled) return;
    this._disabled = value;
    if (this._node) call('dom.sheet', this._node._id, 'disabled', value);
    else for (const root of this._owners) adopt(root);
  }
}
class CSSStyleSheet extends StyleSheet {
  constructor(options = {}, node = null) {
    super();
    this._id = sheetIds++;
    this._node = node;
    this._text = null;
    this._source = null;
    this._tree = [];
    this._rules = null;
    this._owners = new Set();
    this._live = false;
    this._disabled = !!options.disabled;
    this._mediaText =
      typeof options.media === 'string' ? options.media : Array.from(options.media ?? []).join(', ');
  }
  // Rules of a constructed sheet are parsed from `_source` when first read. `_source` is the text Rust has, until a rule edit.
  get _data() {
    return (this._tree ??= call('dom.constructed', 0, 'parse', this._source));
  }
  _sync() {
    if (!this._node) return;
    const value = text(this._node._m);
    if (value === this._text) return;
    this._text = value;
    this._tree = call('dom.css', this._node._id);
    if (this._rules)
      this._rules.splice(0, this._rules.length, ...this._data.map(data => makeRule(this, this, data)));
  }
  _edit(kind, path, value = '') {
    let result = null;
    this._source = null;
    if (path && this._node) result = call('dom.sheet', this._node._id, kind, value, path);
    else if (path && this._live) result = call('dom.constructed', this._id, kind, value, path);
    else if (kind === 'insert') {
      const parsed = call('dom.constructed', 0, 'parse', value);
      result = parsed.length === 1 && parsed[0][0] !== 'other' ? parsed[0] : { error: 'SyntaxError' };
    } else if (kind === 'keyframe')
      result = call('dom.constructed', 0, 'parse', `@keyframes x{${value}}`)[0]?.[2];
    else if (kind === 'selector') {
      const parsed = call('dom.constructed', 0, 'parse', `${value}{}`);
      result = parsed.length === 1 && parsed[0][0] === 'style' ? parsed[0][1] : { error: 'SyntaxError' };
    }
    if (result?.error) throw new DOMException(`Failed to ${kind} the CSS rule`, result.error);
    return result;
  }
  get cssRules() {
    this._sync();
    return (this._rules ??= CSSRuleList.from(this._data, data => makeRule(this, this, data)));
  }
  get rules() {
    return this.cssRules;
  }
  insertRule(rule, index = 0) {
    const rules = this.cssRules;
    index = Number(index) >>> 0;
    if (index > rules.length) throw new DOMException('Invalid rule index', 'IndexSizeError');
    const data = this._edit('insert', [index], String(rule));
    this._data.splice(index, 0, data);
    rules.splice(index, 0, makeRule(this, this, data));
    return index;
  }
  deleteRule(index) {
    const rules = this.cssRules;
    index = Number(index) >>> 0;
    if (index >= rules.length) throw new DOMException('Invalid rule index', 'IndexSizeError');
    this._edit('delete', [index]);
    this._data.splice(index, 1);
    rules.splice(index, 1);
  }
  addRule(selector = 'undefined', style = 'undefined', index) {
    this.insertRule(`${selector}{${style}}`, index ?? this.cssRules.length);
    return -1;
  }
  removeRule(index = 0) {
    this.deleteRule(index);
  }
  replaceSync(value) {
    if (this._node) throw new DOMException('Only constructed sheets can be replaced', 'NotAllowedError');
    value = String(value).replace(/@import\s[^;]*;?/g, '');
    this._source = value;
    this._tree = null;
    if (this._live) this._tree = call('dom.constructed', this._id, this._rules ? 'replace' : 'load', value);
    if (this._rules)
      this._rules.splice(0, this._rules.length, ...this._data.map(data => makeRule(this, this, data)));
  }
  replace(value) {
    try {
      this.replaceSync(value);
      return Promise.resolve(this);
    } catch (error) {
      return Promise.reject(error);
    }
  }
}
const adopt = root =>
  call(
    'dom.adopt',
    root === document ? 0 : root._id,
    (root._adopted ?? [])
      .filter(sheet => {
        if (sheet._disabled) return false;
        if (!sheet._mediaText.trim()) return true;
        if (!sheet._query) {
          const query = (sheet._query = matchMedia(sheet._mediaText));
          query.addEventListener('change', () => {
            if (sheet._query === query) for (const root of sheet._owners) adopt(root);
          });
        }
        return sheet._query.matches;
      })
      .map(sheet => sheet._id)
  );
const adoptedSheets = root => {
  const apply = list => {
    for (const sheet of list)
      if (!(sheet instanceof CSSStyleSheet) || sheet._node)
        throw new DOMException('Only constructed sheets can be adopted', 'NotAllowedError');
    const previous = root._adopted ?? [];
    root._adopted = list;
    for (const sheet of previous) if (!list.includes(sheet)) sheet._owners.delete(root);
    for (const sheet of list) {
      sheet._owners.add(root);
      if (!sheet._live) {
        sheet._live = true;
        call('dom.constructed', sheet._id, 'load', sheet._source ?? sheet._data.map(ruleText).join('\n'));
      }
    }
    for (const sheet of previous)
      if (!sheet._owners.size && sheet._live) {
        sheet._live = false;
        call('dom.constructed', sheet._id, 'drop');
      }
    adopt(root);
  };
  const list = [];
  return {
    list,
    proxy: new Proxy(list, {
      set(target, key, value) {
        if (key !== 'length' && !(value instanceof CSSStyleSheet))
          throw new TypeError('Expected a CSSStyleSheet');
        const next = target.slice();
        next[key] = value;
        const list = next.filter(Boolean),
          previous = root._adopted ?? [];
        if (list.length !== previous.length || list.some((sheet, i) => sheet !== previous[i])) apply(list);
        Reflect.set(target, key, value);
        return true;
      },
      deleteProperty(target, key) {
        Reflect.deleteProperty(target, key);
        apply(target.filter(Boolean));
        return true;
      }
    }),
    apply
  };
};
const adoptedProperty = {
  configurable: true,
  get() {
    return (this._adoption ??= adoptedSheets(this)).proxy;
  },
  set(sheets) {
    const adoption = (this._adoption ??= adoptedSheets(this)),
      list = Array.from(sheets);
    adoption.apply(list);
    adoption.list.splice(0, adoption.list.length, ...list);
  }
};
const styleSheetsOf = root => {
  const sheets = new StyleSheetList(),
    stack = [...root._m.kids].reverse();
  while (stack.length) {
    const rec = stack.pop();
    if (rec.tag === 'style' || rec.tag === 'link') {
      const sheet = of(rec).sheet;
      if (sheet) sheets.push(sheet);
    }
    if (rec.tag !== 'template' && rec.tag !== 'noscript')
      for (let i = rec.kids.length; i--;) stack.push(rec.kids[i]);
  }
  return sheets;
};
// The renderer gets the text of each range of a highlight, again when the range changes. Ranges over more nodes,
// static ones and ones outside the document are loose: a change of the tree can also change their text.
let highlightOrder = '[]',
  highlightIds = 0,
  rangeIds = 0;
const rangeParts = range => {
  const { startContainer: node, startOffset: start, endContainer: end, endOffset: to } = range;
  if (!node.isConnected || (end !== node && end.getRootNode() !== node.getRootNode())) return [];
  if (node === end && node.nodeType === 3) return to > start ? [[node._id, start, to]] : [];
  return call('dom.rangeNodes', node._id, start, end._id, to).filter(part => part[2] > part[1]);
};
const queueHighlights = () => {
  if (highlightsQueued) return;
  highlightsQueued = true;
  microtask(() => {
    highlightsQueued = false;
    const tree = highlightShape !== shape,
      updates = [],
      order = JSON.stringify(
        [...highlights]
          .sort((a, b) => a[1]._priority - b[1]._priority)
          .map(([name, highlight]) => [name, highlight._id])
      );
    highlightShape = shape;
    for (const highlight of new Set(highlights.values())) {
      if (tree) for (const range of highlight._loose) highlight._dirty.add(range);
      for (const range of highlight._dirty) {
        const inside = highlight.has(range),
          parts = inside ? rangeParts(range) : [],
          sent = parts.length === 1 ? parts[0].join() : parts.length ? JSON.stringify(parts) : '';
        const loose =
          inside &&
          (range instanceof StaticRange ||
            range.startContainer !== range.endContainer ||
            range.startContainer.nodeType !== 3 ||
            !range.startContainer.isConnected);
        if (loose !== highlight._loose.has(range)) {
          looseRanges += loose ? 1 : -1;
          if (loose) highlight._loose.add(range);
          else highlight._loose.delete(range);
        }
        if ((highlight._sent.get(range) ?? '') !== sent) {
          updates.push([highlight._id, (range._highlightId ??= ++rangeIds), parts]);
          if (sent) highlight._sent.set(range, sent);
          else highlight._sent.delete(range);
        }
      }
      highlight._dirty.clear();
    }
    if (updates.length || order !== highlightOrder)
      call('dom.highlights', order === highlightOrder ? null : json(order), updates);
    highlightOrder = order;
  });
};
class Highlight extends Set {
  constructor(...ranges) {
    super();
    this._id = ++highlightIds;
    this._priority = 0;
    this._names = 0;
    this._dirty = new Set();
    this._loose = new Set();
    this._sent = new Map();
    this.type = 'highlight';
    for (const range of ranges) this.add(range);
  }
  get priority() {
    return this._priority;
  }
  set priority(value) {
    this._priority = Number(value) | 0;
    if (this._names) queueHighlights();
  }
  _touch(range) {
    this._dirty.add(range);
    if (this._names) queueHighlights();
  }
  add(range) {
    if (!(range instanceof Range) && !(range instanceof StaticRange)) throw new TypeError('Expected a range');
    if (!this.has(range)) {
      super.add(range);
      (range._lit ??= new Set()).add(this);
      this._touch(range);
    }
    return this;
  }
  delete(range) {
    const found = super.delete(range);
    if (found) {
      range._lit.delete(this);
      this._touch(range);
    }
    return found;
  }
  clear() {
    for (const range of [...this]) this.delete(range);
  }
}
const nameHighlight = (highlight, by) => {
  highlight._names += by;
  // The renderer forgets a highlight without a name.
  if (!highlight._names) {
    looseRanges -= highlight._loose.size;
    highlight._loose.clear();
    highlight._sent.clear();
    for (const range of highlight) highlight._dirty.add(range);
  }
  queueHighlights();
};
class HighlightRegistry extends Map {
  set(name, highlight) {
    if (!(highlight instanceof Highlight)) throw new TypeError('Expected a Highlight');
    const old = this.get((name = String(name)));
    if (old !== highlight) {
      super.set(name, highlight);
      nameHighlight(highlight, 1);
      if (old) nameHighlight(old, -1);
    }
    return this;
  }
  delete(name) {
    const old = this.get((name = String(name))),
      found = super.delete(name);
    if (found) nameHighlight(old, -1);
    return found;
  }
  clear() {
    for (const name of [...this.keys()]) this.delete(name);
  }
}
const highlights = new HighlightRegistry();
const CSS = {
  highlights,
  supports(name, value) {
    return call('dom.supports', String(name), arguments.length > 1 ? String(value) : null);
  },
  escape(value) {
    value = String(value);
    let out = '';
    for (let i = 0; i < value.length; i++) {
      const c = value.charCodeAt(i);
      if (c === 0) out += '�';
      else if (
        c <= 31 ||
        c === 127 ||
        ((i === 0 || (i === 1 && value.charCodeAt(0) === 45)) && c >= 48 && c <= 57)
      )
        out += '\\' + c.toString(16) + ' ';
      else if (i === 0 && c === 45 && value.length === 1) out += '\\-';
      else if (
        c >= 128 ||
        c === 45 ||
        c === 95 ||
        (c >= 48 && c <= 57) ||
        (c >= 65 && c <= 90) ||
        (c >= 97 && c <= 122)
      )
        out += value[i];
      else out += '\\' + value[i];
    }
    return out;
  },
  registerProperty(definition) {
    if (definition?.name === undefined || definition.inherits === undefined)
      throw new TypeError('Expected a name and inherits');
    const result = call(
      'dom.registerProperty',
      String(definition.name),
      String(definition.syntax ?? '*'),
      !!definition.inherits,
      definition.initialValue === undefined ? null : String(definition.initialValue)
    );
    if (result?.error) throw new DOMException('Invalid property registration', result.error);
  }
};
