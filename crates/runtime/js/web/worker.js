'use strict';
globalThis.__appsWorkers = (call, nativeAccess, task, fail, blobBytes, take, jsExecute) => {
  const internal = globalThis.__appsInternal;
  const cryptoCodec = globalThis.__appsCryptoCodec, { decode: decodeBytes } = globalThis.__appsBytes;
  const stringify = JSON.stringify.bind(JSON), parse = JSON.parse.bind(JSON);
  delete globalThis.__appsCryptoCodec;
  if (!nativeAccess) delete globalThis.__appsBytes;
  const fresh = new WeakSet();
  // `take` moves the memory of an ArrayBuffer out of this thread, or shares the value. It gives a number for the
  // native side, or undefined when it can't, like for the memory of a WebAssembly instance that is not shared.
  const shared = value => globalThis.SharedArrayBuffer !== undefined && value instanceof SharedArrayBuffer;
  // A compiled module and a shared memory are the same object in every thread that gets them.
  const wasm = value => globalThis.WebAssembly !== undefined && (value instanceof WebAssembly.Memory || value instanceof WebAssembly.Module);
  const uncloneable = () => { throw new DOMException('An object could not be cloned.', 'DataCloneError'); }, detached = () => { throw new DOMException('An ArrayBuffer is detached and could not be cloned.', 'DataCloneError'); };
  // Dropped files keep their index on the way to the preload script, for `webUtils.getPathForFile()`.
  const files = new WeakMap(), boxes = [Number, String, Boolean, BigInt];
  // Clone text can come from a page, so its names find classes only in these fixed lists, never on `globalThis`.
  const errors = Object.assign(Object.create(null), { EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError });
  const TypedArray = Object.getPrototypeOf(Uint8Array), typedName = Object.getOwnPropertyDescriptor(TypedArray.prototype, Symbol.toStringTag).get;
  // Values of the first format name subclasses too, like `Buffer`.
  const views = Object.assign(Object.create(null), { DataView, Buffer: Uint8Array });
  for (const name of ['Int8Array', 'Uint8Array', 'Uint8ClampedArray', 'Int16Array', 'Uint16Array', 'Int32Array', 'Uint32Array', 'Float16Array', 'Float32Array', 'Float64Array', 'BigInt64Array', 'BigUint64Array']) if (globalThis[name]) views[name] = globalThis[name];
  // True when a JSON round trip gives the same value as a structured clone: no shared objects and no types
  // that JSON changes.
  const plain = value => {
    if (Object.prototype.toJSON !== undefined || Array.prototype.toJSON !== undefined) return false;
    const seen = new Set();
    const walk = value => {
      if (value === null) return true;
      const type = typeof value;
      if (type === 'string' || type === 'boolean') return true;
      if (type === 'number') return Number.isFinite(value) && !Object.is(value, -0);
      if (type !== 'object' || seen.has(value)) return false;
      seen.add(value);
      if (Array.isArray(value)) { for (let i = 0; i < value.length; i++) if (!walk(value[i])) return false; return true; }
      const proto = Object.getPrototypeOf(value);
      if (proto !== Object.prototype && proto !== null) return false;
      const keys = Object.keys(value);
      for (let i = 0; i < keys.length; i++) if (!walk(value[keys[i]])) return false;
      return true;
    };
    return walk(value);
  };
  // `extend` gives the node of a value that only the context bridge can send, like a function, or undefined.
  const graph = (value, buffers, transfer, extend) => {
    const seen = new Map(), nodes = [];
    const visit = value => {
      const type = typeof value;
      if (type === 'number') return Number.isFinite(value) && !Object.is(value, -0) ? value : { n: Object.is(value, -0) ? '-0' : String(value) };
      if (type === 'string' || type === 'boolean' || value === null) return value;
      if (type === 'undefined') return { u: true };
      if (type === 'bigint') return { b: String(value) };
      if (type === 'symbol' || type === 'function' && !extend) uncloneable();
      if (seen.has(value)) return { r: seen.get(value) };
      const id = nodes.length; seen.set(value, id); nodes.push(null);
      let node, box;
      const proto = Object.getPrototypeOf(value);
      // Most values are plain objects and arrays, so they skip the type checks.
      if (proto === Object.prototype || proto === null) node = ['object', Object.keys(value).map(k => [k, visit(value[k])])];
      else if (Array.isArray(value)) { const items = []; for (let i = 0; i < value.length; i++) items.push(i in value ? visit(value[i]) : { h: true }); node = ['array', items]; }
      else if (extend && (node = extend(value)) !== undefined);
      else if (type === 'function') uncloneable();
      else if (globalThis.CryptoKey && value instanceof CryptoKey) node = ['crypto', cryptoCodec.encode(value)];
      else if (globalThis.ImageBitmap && value instanceof ImageBitmap) { const [width, height, bytes] = value._wire(); fresh.add(bytes.buffer); node = ['bitmap', width, height, visit(bytes.buffer)]; }
      else if (globalThis.ElementImage && value instanceof ElementImage) { const [size, bytes] = value._wire(); fresh.add(bytes.buffer); node = ['element', size, visit(bytes.buffer)]; }
      else if (globalThis.OffscreenCanvas && value instanceof OffscreenCanvas) { if (!transfer?.includes(value)) throw new DOMException('An OffscreenCanvas must be transferred', 'DataCloneError'); node = ['offscreen', ...value._wire()]; }
      else if (value instanceof ArrayBuffer) node = value.detached ? detached() : ['buffer', buffers ? buffers.push(value) - 1 : new Uint8Array(value).toBase64()];
      else if (shared(value)) node = ['buffer', buffers ? buffers.push(value) - 1 : uncloneable()];
      else if (wasm(value)) node = ['wasm', buffers ? buffers.push(value) - 1 : uncloneable()];
      else if (ArrayBuffer.isView(value)) node = ['view', typedName.call(value) ?? 'DataView', visit(value.buffer), value.byteOffset, value.byteLength];
      else if (value instanceof Date) node = ['date', visit(value.getTime())];
      else if (value instanceof RegExp) node = ['regexp', value.source, value.flags];
      else if (value instanceof Map) node = ['map', [...value].map(([k, v]) => [visit(k), visit(v)])];
      else if (value instanceof Set) node = ['set', [...value].map(visit)];
      else if (value instanceof DOMException) node = ['dom', value.name, value.message];
      // As in Chrome, a clone keeps the own message and cause, and its prototype only for the standard names.
      else if (value instanceof Error) { const message = Object.getOwnPropertyDescriptor(value, 'message'), cause = Object.getOwnPropertyDescriptor(value, 'cause'), { name, stack } = value; node = ['error', typeof name === 'string' && errors[name] ? name : 'Error', message && 'value' in message ? String(message.value) : null, typeof stack === 'string' ? stack : null, ...cause && 'value' in cause ? [visit(cause.value)] : []]; }
      else if ((box = boxes.find(Type => value instanceof Type))) node = ['boxed', visit(box.prototype.valueOf.call(value))];
      else if (value instanceof Blob) node = ['blob', value.type, visit(blobBytes(value)), value.name ?? null, value.lastModified ?? null, files.get(value) ?? null];
      else if (globalThis.ImageData && value instanceof ImageData) node = ['pixels', visit(value.data), value.width, value.height];
      else if (globalThis.FileList && value instanceof FileList) node = ['array', Array.from(value, visit)];
      else if (Object.prototype.toString.call(value) === '[object Object]') node = ['object', Object.keys(value).map(k => [k, visit(value[k])])];
      else uncloneable();
      nodes[id] = node; return { r: id };
    };
    return { value: visit(value), nodes };
  };
  // the plain form holds the value itself, not a copy, so serialize the result at once.
  const encode = (value, buffers, transfer, extend) => plain(value) ? { p: value } : graph(value, buffers, transfer, extend);
  const failure = (name, message) => Object.assign(new (errors[name] ?? Error)(message), { name });
  // `revive` makes the value of a node that `extend` gave.
  const decode = (wire, buffers, revive) => {
    if (!wire) return undefined;
    if (!wire.nodes) return wire.p;
    const created = new Map();
    let received;
    const visit = value => {
      if (value === null || typeof value !== 'object') return value;
      if (value.u) return undefined;
      if (value.b !== undefined) return BigInt(value.b);
      if (value.n !== undefined) return value.n === '-0' ? -0 : Number(value.n);
      const id = value.r;
      if (created.has(id)) return created.get(id);
      const node = wire.nodes[id]; let result;
      switch (node[0]) {
        case 'crypto': result = cryptoCodec.decode(node[1]); break;
        case 'bitmap': result = ImageBitmap._revive(node[1], node[2], new Uint8Array(visit(node[3]))); break;
        case 'offscreen': result = OffscreenCanvas._revive(node[1], node[2], node[3]); break;
        case 'element': result = ElementImage._revive(node[1], new Uint8Array(visit(node[2]))); break;
        case 'buffer': result = typeof node[1] === 'number' ? (received ??= buffers())[node[1]].buffer : (typeof node[1] === 'string' ? decodeBytes(node[1]) : new Uint8Array(node[1])).buffer; break;
        case 'view': {
          const buffer = visit(node[2]), Type = views[node[1]];
          if (!Type) throw new DOMException('Invalid clone data', 'DataCloneError');
          result = Type === DataView ? new DataView(buffer, node[3], node[4]) : new Type(buffer, node[3], node[4] / Type.BYTES_PER_ELEMENT);
          break;
        }
        case 'date': result = new Date(visit(node[1])); break;
        case 'regexp': result = new RegExp(node[1], node[2]); break;
        case 'map': result = new Map(); break;
        case 'set': result = new Set(); break;
        case 'array': result = []; break;
        case 'object': result = {}; break;
        case 'dom': result = new DOMException(node[2], node[1]); break;
        // As in Chrome, an error without a stack gets none, not the frames of this decode.
        case 'error': result = new (errors[node[1]] ?? Error)(node[2] ?? undefined); if (node[3] === null) delete result.stack; else result.stack = node[3]; break;
        case 'boxed': result = Object(visit(node[1])); break;
        case 'wasm': result = (received ??= buffers())[node[1]]; break;
        case 'blob': result = node[3] === null ? new Blob([visit(node[2])], { type: node[1] }) : new File([visit(node[2])], node[3], { type: node[1], lastModified: node[4] }); if (node[5] != null) files.set(result, node[5]); break;
        case 'pixels': result = new ImageData(visit(node[1]), node[2], node[3]); break;
        default: if (!revive) throw new DOMException('Invalid clone data', 'DataCloneError'); result = revive(node);
      }
      created.set(id, result);
      if (node[0] === 'map') for (const [k, v] of node[1]) result.set(visit(k), visit(v));
      if (node[0] === 'set') for (const v of node[1]) result.add(visit(v));
      if (node[0] === 'array') for (const v of node[1]) if (v !== null && typeof v === 'object' && v.h) result.length++; else result.push(visit(v));
      if (node[0] === 'object') for (const [k, v] of node[1]) Object.defineProperty(result, k, { value: visit(v), enumerable: true, writable: true, configurable: true });
      if (node[0] === 'error' && node.length > 4) Object.defineProperty(result, 'cause', { value: visit(node[4]), writable: true, configurable: true });
      return result;
    };
    return visit(wire.value);
  };
  const transfers = options => {
    const values = Array.from(Array.isArray(options) ? options : options?.transfer ?? []);
    if (new Set(values).size !== values.length || values.some(v => !(v instanceof ArrayBuffer) && !(globalThis.ImageBitmap && v instanceof ImageBitmap) && !(globalThis.OffscreenCanvas && v instanceof OffscreenCanvas) && !(globalThis.ElementImage && v instanceof ElementImage))) throw new DOMException('Only ArrayBuffer, ImageBitmap, ElementImage and OffscreenCanvas can be transferred', 'DataCloneError');
    if (values.some(v => v instanceof ArrayBuffer && v.detached)) detached();
    return values;
  };
  // Memory that the sender gives up, and shared memory, go as a number from `take`. The native side copies other
  // bytes during the call. A message that waits in JavaScript ('wait') needs its own copy, because the caller can
  // change its buffers before the message leaves. A message with several readers ('many') moves no memory,
  // because each reader needs its own.
  const message = (value, options, mode) => {
    const transfer = transfers(options), buffers = [], text = stringify(encode(value, buffers, transfer));
    const wire = [text, ...buffers.map(buffer => {
      if (shared(buffer) || wasm(buffer)) return take(buffer) ?? uncloneable();
      if (!fresh.has(buffer) && !transfer.includes(buffer)) return new Uint8Array(mode === 'wait' ? buffer.slice(0) : buffer);
      // A small buffer is cheaper to copy than to move.
      return mode !== 'many' && buffer.byteLength > 16384 && take(buffer) || new Uint8Array(transfer.includes(buffer) ? buffer.transfer() : buffer);
    })];
    for (const item of transfer) if (item._detach) item._detach(); else if (!item.detached) item.transfer(0);
    return wire;
  };
  // A clone in the same thread keeps shared memory, moves what the transfer list gives and copies other buffers.
  const clone = (value, transfer) => {
    if (plain(value)) return value !== null && typeof value === 'object' ? parse(stringify(value)) : value;
    const buffers = [], wire = graph(value, buffers, transfer);
    return decode(wire, () => buffers.map(buffer => wasm(buffer) ? buffer : new Uint8Array(shared(buffer) || fresh.has(buffer) ? buffer : transfer?.includes(buffer) ? buffer.transfer() : buffer.slice(0))));
  };
  if (!globalThis.structuredClone) globalThis.structuredClone = (value, options) => {
    const transfer = transfers(options), result = clone(value, transfer);
    for (const item of transfer) if (item._detach) item._detach(); else if (!item.detached) item.transfer(0);
    return result;
  };
  globalThis.__appsStorageClone = { encode, decode, clone };
  class Endpoint extends EventTarget {
    _listeners = new Map();
    _messageListeners = new Set();
    _referenced = true;
    addEventListener(type, listener, options) { super.addEventListener(type, listener, options); if (type === 'message' && listener && !options?.signal?.aborted) this._messageListeners.add(listener); }
    removeEventListener(type, listener, options) { super.removeEventListener(type, listener, options); if (type === 'message') this._messageListeners.delete(listener); }
    on(type, listener) { const list = this._listeners.get(type) ?? []; list.push(listener); this._listeners.set(type, list); return this; }
    once(type, listener) { const once = (...args) => { this.off(type, once); listener(...args); }; return this.on(type, once); }
    off(type, listener) { this._listeners.set(type, (this._listeners.get(type) ?? []).filter(fn => fn !== listener)); return this; }
    addListener(type, listener) { return this.on(type, listener); }
    removeListener(type, listener) { return this.off(type, listener); }
    removeAllListeners(type) { if (type === undefined) this._listeners.clear(); else this._listeners.delete(type); return this; }
    listenerCount(type) { return this._listeners.get(type)?.length ?? 0; }
    setMaxListeners() { return this; }
    emit(type, value) { const count = this.listenerCount(type); this._emit(type, value); return count > 0; }
    ref() { this._referenced = true; return this; }
    unref() { this._referenced = false; return this; }
    hasRef() { return this._referenced; }
    // A listener that throws must not stop the events that follow it.
    _emit(type, value) {
      this.dispatchEvent(type === 'message' ? new MessageEvent(type, { data: value }) : type === 'error' ? new ErrorEvent(type, { error: value, message: value.message, filename: value.filename, lineno: value.lineno, colno: value.colno }) : new Event(type));
      for (const listener of [...this._listeners.get(type) ?? []]) try { listener(value); } catch (error) { fail(error); }
    }
  }
  const info = call('web.worker.info'), sharedScope = typeof info.name === 'string', parentPort = info.main || sharedScope ? null : new Endpoint();
  if (parentPort) {
    parentPort.postMessage = (value, options) => { call('web.worker.post', 0, ...message(value, options)); };
    parentPort.close = () => call('web.worker.close');
    globalThis.postMessage = parentPort.postMessage;
    globalThis.close = parentPort.close;
    internal.__appsHandlers(globalThis, ['message', 'messageerror']);
    internal.__appsWorkerReceive = (text, _, buffers) => { const data = decode(parse(text), () => buffers); parentPort._emit('message', data); dispatchEvent(new MessageEvent('message', { data })); };
  }
  // As in browsers, a page worker stays alive after an error that it does not handle, and its `Worker` gets it.
  const report = parentPort && !nativeAccess ? event => call('web.worker.error', String(event.message), String(event.filename ?? ''), event.lineno >>> 0, event.colno >>> 0) : undefined;
  const workers = new Map();
  class Worker extends Endpoint {
    _queue = [];
    _closed = false;
    constructor(source, options = {}, node) {
      super();
      const start = (text, bundled = false) => {
        if (this._closed) return;
        this.threadId = call('web.worker.start', text, nativeAccess, bundled, node === true, ...message(options.workerData));
        workers.set(this.threadId, this);
        for (const message of this._queue.splice(0)) call('web.worker.send', this.threadId, ...message);
      };
      const url = String(source), failed = error => { this._discard(); this._emit('error', error); };
      if (options.eval && nativeAccess) start(url);
      // A bundled worker starts at once, so that `threadId` is known. Its load error still comes as an event.
      else if (url.startsWith('apps:')) try { start(url, true); } catch (error) { Promise.resolve().then(() => failed(error)); }
      else if (/^(?:data|blob):/.test(url)) {
        if (!nativeAccess && !jsExecute) throw new DOMException(`Workers from ${url.slice(0, url.indexOf(':'))} URLs need the jsExecute feature. Add "jsExecute" to "features" in package.json`, 'SecurityError');
        Promise.resolve().then(async () => {
          if (url.startsWith('blob:')) return start(await (await fetch(url)).text());
          const comma = url.indexOf(','); start(url.slice(0, comma).endsWith(';base64') ? new TextDecoder().decode(Uint8Array.fromBase64(url.slice(comma + 1))) : decodeURIComponent(url.slice(comma + 1)));
        }).catch(failed);
      }
      else if (nativeAccess && !/^[a-z][a-z0-9+.-]+:/i.test(url.replace(/^file:/, ''))) start(__apps.fs.readFileSync(url.startsWith('file:') ? decodeURIComponent(new URL(url).pathname) : url, 'utf8'));
      else throw new DOMException('Workers can only load bundled or local scripts', 'SecurityError');
    }
    postMessage(value, options) {
      if (this._closed) return;
      const wire = message(value, options, this.threadId === undefined && 'wait');
      if (this.threadId === undefined) this._queue.push(wire); else call('web.worker.send', this.threadId, ...wire);
    }
    // Messages that never leave give back the memory that they hold.
    _discard() { this._closed = true; for (const message of this._queue.splice(0)) for (const item of message) if (typeof item === 'number') take(item); }
    terminate() {
      this._discard();
      if (this._exitCode !== undefined) return Promise.resolve(this._exitCode);
      if (this.threadId === undefined) return Promise.resolve(0);
      call('web.worker.terminate', this.threadId);
      return new Promise(resolve => this.once('exit', resolve));
    }
  }
  class NodeWorker extends Worker { constructor(source, options) { super(source, options, true); } }
  class MessagePort extends Endpoint {
    _closed = false;
    _started = false;
    _pending = [];
    postMessage(value, options) {
      if (this._closed || this._peer._closed) return;
      const target = this._peer;
      target._pending.push(structuredClone(value, Array.isArray(options) ? { transfer: options } : options));
      if (target._started) target._deliver();
    }
    get onmessage() { return this._handler ?? null; }
    set onmessage(handler) {
      if (this._handler) this.removeEventListener('message', this._handler);
      this._handler = typeof handler === 'function' ? handler : null;
      if (this._handler) { this.addEventListener('message', this._handler); this.start(); }
    }
    // Dispatch messages as tasks so React yields to style and paint. Microtasks run before the frame.
    _deliver() { task(() => { if (!this._closed && this._pending.length) this._emit('message', this._pending.shift()); }); }
    start() { if (this._started) return; this._started = true; for (let i = 0; i < this._pending.length; i++) this._deliver(); }
    close() { this._closed = true; this._pending.length = 0; }
    on(type, listener) { super.on(type, listener); if (type === 'message') this.start(); return this; }
  }
  // A port of a connection to a shared worker, on either side.
  class RemotePort extends MessagePort {
    _queue = [];
    constructor(op, id) { super(); this._op = op; this._id = id; }
    postMessage(value, options) {
      if (this._closed) return;
      const wire = message(value, options, this._id === undefined && 'wait');
      if (this._id === undefined) this._queue.push(wire); else call(this._op, this._id, ...wire);
    }
    _receive(data) { if (this._closed) return; this._pending.push(data); if (this._started) this._deliver(); }
  }
  const links = new Map();
  if (sharedScope) {
    const ports = new Map();
    Object.assign(globalThis, { name: info.name, close: () => call('web.worker.close') });
    internal.__appsHandlers(globalThis, ['connect']);
    internal.__appsWorkerConnect = id => {
      const port = new RemotePort('web.worker.post', id), event = new MessageEvent('connect', { data: '', ports: [port], source: port });
      ports.set(id, port); dispatchEvent(event);
    };
    internal.__appsWorkerDisconnect = id => { ports.get(id)?.close(); ports.delete(id); };
    internal.__appsWorkerReceive = (text, id, buffers) => { const data = decode(parse(text), () => buffers); ports.get(id)?._receive(data); };
  }
  // As in browsers, all pages of the app that make a SharedWorker with the same URL and name connect to one worker.
  class SharedWorker extends EventTarget {
    constructor(source, options) {
      super();
      const url = String(source), name = String((options !== null && typeof options === 'object' ? options.name : options) ?? ''), port = this.port = new RemotePort('web.worker.send');
      const start = (text, bundled = false) => {
        if (port._closed) return;
        const id = port._id = call('web.worker.shared', url, name, text, bundled);
        links.set(id, port); port._worker = this;
        for (const wire of port._queue.splice(0)) call('web.worker.send', id, ...wire);
      };
      const failed = error => { port._queue.length = 0; this.dispatchEvent(new ErrorEvent('error', { error, message: error.message })); };
      if (url.startsWith('apps:')) try { start(url, true); } catch (error) { Promise.resolve().then(() => failed(error)); }
      else if (/^(?:data|blob):/.test(url)) {
        if (!jsExecute) throw new DOMException(`Workers from ${url.slice(0, url.indexOf(':'))} URLs need the jsExecute feature. Add "jsExecute" to "features" in package.json`, 'SecurityError');
        Promise.resolve().then(async () => {
          if (url.startsWith('blob:')) return start(await (await fetch(url)).text());
          const comma = url.indexOf(','); start(url.slice(0, comma).endsWith(';base64') ? new TextDecoder().decode(Uint8Array.fromBase64(url.slice(comma + 1))) : decodeURIComponent(url.slice(comma + 1)));
        }).catch(failed);
      }
      else throw new DOMException('Workers can only load bundled scripts', 'SecurityError');
    }
  }
  if (!nativeAccess && info.main) globalThis.SharedWorker = SharedWorker;
  class MessageChannel { constructor() { this.port1 = new MessagePort(); this.port2 = new MessagePort(); this.port1._peer = this.port2; this.port2._peer = this.port1; } }
  const channels = new Map();
  let subscriber = null;
  const dispatch = (name, data, except) => { for (const channel of channels.get(name) ?? []) if (channel !== except) { const copy = structuredClone(data); task(() => { if (channels.get(name)?.has(channel)) channel.dispatchEvent(new MessageEvent('message', { data: copy })); }); } };
  class BroadcastChannel extends EventTarget {
    #name; #closed = false;
    _referenced = true;
    constructor(name) {
      super(); this.#name = String(name);
      if (!channels.has(this.#name)) { channels.set(this.#name, new Set()); call('web.worker.channel.subscribe', subscriber ??= call('web.worker.channel.open'), this.#name, true); }
      channels.get(this.#name).add(this);
    }
    get name() { return this.#name; }
    postMessage(value) {
      if (this.#closed) throw new DOMException('BroadcastChannel is closed', 'InvalidStateError');
      dispatch(this.#name, value, this);
      call('web.worker.channel.post', subscriber, this.#name, ...message(value, undefined, 'many'));
    }
    close() {
      if (this.#closed) return;
      this.#closed = true;
      const set = channels.get(this.#name);
      set.delete(this);
      if (!set.size) { channels.delete(this.#name); call('web.worker.channel.subscribe', subscriber, this.#name, false); }
    }
    ref() { this._referenced = true; return this; }
    unref() { this._referenced = false; return this; }
  }
  for (const [Type, names] of [[Endpoint, ['message', 'messageerror', 'error']], [MessagePort, ['messageerror']], [SharedWorker, ['error']], [BroadcastChannel, ['message', 'messageerror']]]) internal.__appsHandlers(Type.prototype, names);
  Object.assign(globalThis, { Worker, MessageChannel, MessagePort, BroadcastChannel });
  return {
    poll(woken) {
      if (woken && channels.size) for (const event of call('web.worker.channel.poll', subscriber)) { const [text, ...buffers] = event.data; for (const channel of channels.get(event.name) ?? []) channel.dispatchEvent(new MessageEvent('message', { data: decode(parse(text), () => buffers) })); }
      if (!workers.size && !links.size) return;
      for (const event of call('web.worker.poll')) {
        const link = links.get(event.id);
        if (link) {
          if (event.kind === 'message') { const [wire, ...buffers] = event.data; link._receive(decode(wire, () => buffers)); }
          else if (event.kind === 'error') link._worker.dispatchEvent(new ErrorEvent('error', { error: new Error(event.message), message: event.message, filename: event.filename, lineno: event.lineno, colno: event.colno }));
          else if (event.kind === 'exit') links.delete(event.id);
          continue;
        }
        const worker = workers.get(event.id); if (!worker) continue;
        if (event.kind === 'message') { const [wire, ...buffers] = event.data; worker._emit('message', decode(wire, () => buffers)); }
        else if (event.kind === 'error') {
          // An error that ended the worker comes as the text `Name: message`.
          const [, name, text] = event.uncaught ? [] : /^(\w+): ([^]*)$/.exec(event.message) ?? [];
          worker._emit('error', Object.assign(name ? failure(name, text) : new Error(event.message), event.uncaught && { filename: event.filename, lineno: event.lineno, colno: event.colno }));
        }
        else if (event.kind === 'online') worker._emit('online');
        else if (event.kind === 'exit') { workers.delete(event.id); worker._closed = true; worker._exitCode = event.code; worker._emit('exit', event.code); }
      }
    },
    report,
    codec: { encode, decode, files },
    pending: () => {
      if (parentPort?._referenced && ((parentPort._listeners.get('message')?.length ?? 0) > 0 || parentPort._messageListeners.size > 0 || typeof parentPort.onmessage === 'function')) return true;
      for (const worker of workers.values()) if (worker._referenced) return true;
      for (const set of channels.values()) for (const channel of set) if (channel._referenced) return true;
      return false;
    },
    api: { Worker: NodeWorker, MessageChannel, MessagePort, BroadcastChannel, isMainThread: info.main, parentPort, workerData: decode(info.data && parse(info.data), () => call('web.worker.buffers')) ?? null, threadId: info.id, SHARE_ENV: Symbol.for('nodejs.worker_threads.SHARE_ENV'),
      receiveMessageOnPort: port => port._pending?.length ? { message: port._pending.shift() } : undefined },
  };
};
