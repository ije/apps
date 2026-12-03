const xmlEscapes = {
    '&': '&amp;',
    '<': '&lt;',
    '>': '&gt;',
    '"': '&quot;',
    '\t': '&#9;',
    '\n': '&#10;',
    '\r': '&#13;'
  },
  xmlText = (value, attr) => value.replace(attr ? /[&<>"\t\n\r]/g : /[&<>]/g, c => xmlEscapes[c]);
class XMLSerializer {
  serializeToString(root) {
    if (!(root instanceof Node)) throw new TypeError('Expected a Node');
    let out = '';
    // Entries: a node, its default namespace, and the prefixes in scope.
    if (root._declaration) out += root._declaration;
    for (const stack = [[root, null, { __proto__: null }]]; stack.length;) {
      const item = stack.pop();
      if (typeof item === 'string') {
        out += item;
        continue;
      }
      const [node, ns, outer] = item,
        type = node.nodeType;
      if (type === 3) out += xmlText(node.data);
      else if (type === 4) out += '<![CDATA[' + node.data + ']]>';
      else if (type === 7) out += '<?' + node.target + (node.data && ' ' + node.data) + '?>';
      else if (type === 8) out += '<!--' + node.data + '-->';
      else if (type === 2) out += xmlText(node.value, true);
      else if (type === 10)
        out +=
          '<!DOCTYPE ' +
          node.name +
          (node.publicId ? ' PUBLIC "' + node.publicId + '"' : node.systemId ? ' SYSTEM' : '') +
          (node.systemId ? ' "' + node.systemId + '"' : '') +
          '>';
      else if (type === 1) {
        const space = node.namespaceURI,
          html = space === XHTML,
          name = node.prefix ? node._m.tag : node.localName,
          attrs = node._m.attrs,
          prefixes = Object.assign({ __proto__: null }, outer);
        for (const [key, value] of attrs) if (key.startsWith('xmlns:')) prefixes[key.slice(6)] = value;
        out += '<' + name;
        if (node.prefix) {
          if (prefixes[node.prefix] !== space) {
            prefixes[node.prefix] = space;
            out += ' xmlns:' + node.prefix + '="' + xmlText(space ?? '', true) + '"';
          }
        } else if (space !== ns && !attrs.has('xmlns')) out += ' xmlns="' + xmlText(space ?? '', true) + '"';
        for (const [key, space] of node._spaces ?? []) {
          const prefix = key.slice(0, key.indexOf(':'));
          if (
            attrs.has(key) &&
            key.includes(':') &&
            prefix !== 'xml' &&
            prefix !== 'xmlns' &&
            prefixes[prefix] !== space
          ) {
            prefixes[prefix] = space;
            out += ' xmlns:' + prefix + '="' + xmlText(space, true) + '"';
          }
        }
        for (const [key, value] of attrs) out += ' ' + key + '="' + xmlText(value, true) + '"';
        const kids = (html && name === 'template' ? node.content : node)._m.kids.map(of);
        if (!kids.length && (!html || voids.test(name))) {
          out += html ? ' />' : '/>';
          continue;
        }
        out += '>';
        stack.push('</' + name + '>');
        for (let i = kids.length; i--;)
          stack.push([kids[i], node.prefix ? (attrs.get('xmlns') ?? ns) : space, prefixes]);
      } else {
        const kids = node._m.kids;
        for (let i = kids.length; i--;) stack.push([of(kids[i]), ns, outer]);
      }
    }
    return out;
  }
}
// As in Chrome, a document is at most this deep.
const xmlDepth = 5000,
  XML = 'http://www.w3.org/XML/1998/namespace',
  XMLNS = 'http://www.w3.org/2000/xmlns/';
const parseXML = (source, type) => {
  const doc = new XMLDocument(type),
    open = [doc],
    scopes = [{ __proto__: null, '': null, xml: XML, xmlns: XMLNS }],
    entities = new Map([
      ['amp', '&'],
      ['lt', '<'],
      ['gt', '>'],
      ['quot', '"'],
      ['apos', "'"]
    ]);
  const link = node => {
    const parent = open.at(-1),
      kid = node._m;
    op(2, parent._id, node._id, -1);
    kid.up = parent._m;
    kid.i = parent._m.kids.push(kid) - 1;
    hold(parent, node);
  };
  let at = 0,
    expanded = 0,
    doctype = false;
  const fail = (message = 'Unexpected token: ' + (source[at] ?? ''), where = at) => {
    throw [message, where];
  };
  const decode = (text, start) =>
    text.includes('&')
      ? text.replace(/&(?:#x([\da-f]+)|#(\d+)|([^\s;&<]+));|&/gi, (found, hex, digits, name, offset) => {
          const code = hex ? parseInt(hex, 16) : digits ? +digits : -1;
          if (code >= 0) {
            if (
              code > 0x10ffff ||
              (code >= 0xd800 && code < 0xe000) ||
              code === 0xfffe ||
              code === 0xffff ||
              (code < 32 && !/[\t\n\r]/.test(String.fromCharCode(code)))
            )
              fail(
                'Invalid character U+' + code.toString(16).toUpperCase().padStart(4, '0'),
                start + offset + found.length - 1
              );
            return String.fromCodePoint(code);
          }
          if (!name) fail('Unexpected token inside entity: ' + (text[offset + 1] ?? ''), start + offset + 1);
          const value =
            entities.get(name) ?? fail('Unexpected entity: ' + name, start + offset + found.length - 1);
          expanded += value.length;
          if (expanded > 1e7) fail('Too much entity text', start + offset);
          return value;
        })
      : text;
  const name = /[A-Za-z_:\u0080-￿][\w:.·\u0080-￿-]*/y,
    space = /[ \t\n\r]*/y;
  const take = pattern => {
    pattern.lastIndex = at;
    const found = pattern.exec(source);
    if (found) at = pattern.lastIndex;
    return found?.[0];
  };
  const until = (end, message = 'Unexpected end of stream') => {
    const stop = source.indexOf(end, at);
    if (stop < 0) {
      at = source.length;
      fail(message);
    }
    const text = source.slice(at, stop);
    at = stop + end.length;
    return text;
  };
  source = source.replace(/\r\n?/g, '\n');
  if (source[0] === '\ufeff') source = source.slice(1);
  const invalid = source.search(/[\0-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]/),
    code = source.charCodeAt(invalid);
  if (invalid >= 0) source = source.slice(0, invalid);
  try {
    if (/^<\?xml\s/.test(source)) {
      at = 5;
      until('?>');
      doc._declaration = source.slice(0, at);
    }
    while (at < source.length) {
      const start = at,
        depth = open.length;
      if (source[at] !== '<') {
        const stop = source.indexOf('<', at),
          text = source.slice(at, stop < 0 ? source.length : stop);
        if (depth === 1) {
          const bad = text.search(/[^ \t\n]/);
          if (bad >= 0) {
            at += bad;
            fail('Unexpected characters outside the root element: ' + source[at]);
          }
          at += text.length;
          continue;
        }
        if (text.includes(']]>')) {
          at += text.indexOf(']]>');
          fail('Unexpected token: ]]>');
        }
        const value = decode(text, at);
        at += text.length;
        link(owned(doc, new Text(create('#text', value), '#text')));
      } else if (source.startsWith('<!--', at)) {
        at += 4;
        const data = until('-->');
        const dashes = (data + '-').indexOf('--');
        if (dashes >= 0)
          fail(`Unexpected token '--' before '${data[dashes + 2] ?? '-'}'`, start + 4 + dashes);
        link(doc.createComment(data));
      } else if (source.startsWith('<![CDATA[', at) && depth > 1) {
        at += 9;
        link(doc.createCDATASection(until(']]>')));
      } else if (source.startsWith('<!DOCTYPE', at) && depth === 1 && !doc.documentElement && !doctype) {
        const found =
          /<!DOCTYPE\s+([^\s>[]+)(?:\s+PUBLIC\s+(?:"([^"]*)"|'([^']*)')(?:\s+(?:"([^"]*)"|'([^']*)'))?|\s+SYSTEM\s+(?:"([^"]*)"|'([^']*)'))?\s*(?:\[([^\]]*)\]\s*)?>/y;
        found.lastIndex = at;
        const [whole, kind, p1, p2, s1, s2, s3, s4, subset] = found.exec(source) ?? fail();
        at += whole.length;
        doctype = true;
        const entity = /<!ENTITY\s+([^\s%"']+)\s+(["'])/g;
        for (let found; subset && (found = entity.exec(subset));) {
          const stop = subset.indexOf(found[2], entity.lastIndex);
          if (stop < 0) break;
          if (!entities.has(found[1]))
            entities.set(
              found[1],
              subset
                .slice(entity.lastIndex, stop)
                .replace(/&#(?:x([\da-f]+)|(\d+));/gi, (_, hex, digits) =>
                  String.fromCodePoint(Math.min(hex ? parseInt(hex, 16) : +digits, 0x10ffff))
                )
            );
          entity.lastIndex = stop + 1;
        }
        link(doc.implementation.createDocumentType(kind, p1 ?? p2 ?? '', s1 ?? s2 ?? s3 ?? s4 ?? ''));
      } else if (source.startsWith('<?', at)) {
        at += 2;
        const target = take(name) ?? fail();
        if (/^xml$/i.test(target)) fail();
        take(space);
        link(doc.createProcessingInstruction(target, until('?>')));
      } else if (source[at + 1] === '/') {
        at += 2;
        const tag = take(name),
          element = open.at(-1);
        take(space);
        if (depth === 1) {
          at = start;
          fail();
        }
        if (source[at] !== '>') fail();
        if (tag !== element._m.tag) fail(`Unexpected closing tag: ${tag} != ${element._m.tag}`);
        at++;
        open.pop();
        scopes.pop();
      } else {
        if (depth === 1 && doc.documentElement) fail();
        at++;
        const tag = take(name) ?? fail(),
          end = at,
          attrs = [],
          places = [],
          own = new Set();
        let scope = scopes.at(-1),
          empty = false;
        if (depth > xmlDepth) fail('Excessive depth in document');
        for (;;) {
          const gap = take(space);
          if (source[at] === '>') {
            at++;
            break;
          }
          if (source.startsWith('/>', at)) {
            at += 2;
            empty = true;
            break;
          }
          if (at >= source.length) fail('Unexpected end of stream');
          if (!gap) fail();
          const place = at,
            key = take(name) ?? fail();
          take(space);
          if (source[at] !== '=') fail();
          at++;
          take(space);
          const quote = source[at];
          if (quote !== '"' && quote !== "'") fail();
          const from = ++at,
            value = until(quote);
          if (value.includes('<')) {
            at = from + value.indexOf('<');
            fail();
          }
          if (own.has(key)) fail(`Attribute '${key}' is redefined`, place);
          own.add(key);
          const text = decode(value.replace(/[\t\n]/g, ' '), from);
          attrs.push(key, text);
          places.push(place);
          if (key === 'xmlns' || key.startsWith('xmlns:')) {
            const prefix = key.slice(6);
            if (
              prefix === 'xmlns' ||
              (prefix === 'xml') !== (text === XML) ||
              text === XMLNS ||
              (prefix && !text)
            )
              fail(`Namespace ${text || 'empty'} can't have the prefix ${prefix || 'xmlns'}`, place);
            if (scope === scopes.at(-1)) scope = Object.assign({ __proto__: null }, scope);
            scope[prefix] = text || null;
          }
        }
        for (let i = 0; i < attrs.length; i += 2) {
          const colon = attrs[i].indexOf(':');
          if (colon < 0) continue;
          const space = scope[attrs[i].slice(0, colon)],
            full = space + ' ' + attrs[i].slice(colon + 1);
          if (space === undefined) fail(`Attribute ${attrs[i]} prefix is unbound`, places[i / 2]);
          if (!/^[^:]+:[^:]+$/.test(attrs[i])) fail(undefined, places[i / 2]);
          if (own.has(full)) fail(`Attribute '${attrs[i].slice(colon + 1)}' is redefined`, places[i / 2]);
          own.add(full);
        }
        const colon = tag.indexOf(':'),
          prefix = colon > 0 ? tag.slice(0, colon) : '';
        if (colon >= 0 && !/^[^:]+:[^:]+$/.test(tag)) fail(undefined, end);
        if (!(prefix in scope)) fail(`Element ${tag} prefix is unbound`, end);
        const id = create(tag),
          element = doc._element(id, scope[prefix], tag);
        if (attrs.length) {
          element._m.attrs = new Attrs(attrs);
          for (let i = 0; i < attrs.length; i += 2) {
            op(4, id, attrs[i], attrs[i + 1]);
            if (attrs[i] === 'id') idAdd(attrs[i + 1], element._m);
          }
        }
        link(element);
        if (!empty) {
          open.push(element);
          scopes.push(scope);
        }
      }
    }
    if (invalid >= 0)
      fail(`Invalid character U+${code.toString(16).toUpperCase().padStart(4, '0')}`, invalid);
    if (open.length > 1) fail('Unexpected end of stream: still inside the root element');
    if (!doc.documentElement) fail('Unexpected end of stream: no root element found');
  } catch (error) {
    if (!Array.isArray(error)) throw error;
    const [message, where] =
        invalid >= 0 && error[1] >= invalid
          ? [`Invalid character U+${code.toString(16).toUpperCase().padStart(4, '0')}`, invalid]
          : error,
      lines = source.slice(0, where).split('\n');
    // As in Chrome, the document keeps what was read before the error, and tells about it in its first element.
    const make = (tag, style, ...kids) => {
      const node = doc.createElementNS(XHTML, tag);
      if (style) node.setAttribute('style', style);
      node.append(...kids);
      return node;
    };
    const report = make(
      'parsererror',
      'display: block; white-space: pre; border: 2px solid #c77; padding: 0 1em 0 1em; margin: 1em; background-color: #fdd; color: black',
      make('h3', '', 'This page contains the following errors:'),
      make(
        'div',
        'font-family:monospace;font-size:12px',
        `error on line ${lines.length} at column ${lines.at(-1).length + 1}: ${message}`
      ),
      make('h3', '', 'Below is a rendering of the page up to the first error.')
    );
    const root = doc.documentElement;
    if (root) root.prepend(report);
    else doc.append(make('html', '', make('body', '', report)));
  }
  return doc;
};
class DOMParser {
  parseFromString(source, type) {
    if (
      type === 'text/xml' ||
      type === 'application/xml' ||
      type === 'application/xhtml+xml' ||
      type === 'image/svg+xml'
    )
      return parseXML(String(source), type);
    if (type !== 'text/html') throw new TypeError(`'${type}' is not a supported type`);
    const doc = wrap(create('#document'));
    load(json(call('dom.html', doc._id, String(source))));
    return doc;
  }
}
Document.parseHTMLUnsafe = html => {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  attachDeclarative();
  return doc;
};
