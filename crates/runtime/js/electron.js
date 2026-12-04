globalThis.__appsElectron = (call, EventEmitter, ready) => {
  class NativeImage {
    #png; #width; #height; #template = false; #bitmap = null;
    constructor(png, width, height) { this.#png = png; this.#width = width; this.#height = height; }
    isEmpty() { return !this.#width || !this.#height; }
    getSize() { return { width: this.#width, height: this.#height }; }
    getAspectRatio() { return this.#height ? this.#width / this.#height : 1; }
    getScaleFactors() { return [1]; }
    toPNG() { return Buffer.from(this.#png); }
    toJPEG(quality = 90) { return this.isEmpty() ? Buffer.alloc(0) : bytes(image({ op: 'jpeg', quality }, this.#png)); }
    // The image keeps its pixels after the first read, as they don't change.
    toBitmap() { return this.isEmpty() ? Buffer.alloc(0) : Buffer.from(this.#bitmap ??= bytes(image({ op: 'bitmap' }, this.#png))); }
    getBitmap() { return this.toBitmap(); }
    toDataURL() { return 'data:image/png;base64,' + this.toPNG().toString('base64'); }
    resize({ width, height } = {}) {
      if (this.isEmpty() || (width === undefined && height === undefined)) return this;
      const ratio = this.#width / this.#height;
      width ??= height * ratio; height ??= width / ratio;
      return result(image({ op: 'resize', width: Math.round(width), height: Math.round(height) }, this.#png));
    }
    crop({ x, y, width, height }) { return this.isEmpty() ? this : result(image({ op: 'crop', x: Math.round(x), y: Math.round(y), width: Math.round(width), height: Math.round(height) }, this.#png)); }
    setTemplateImage(value) { this.#template = !!value; }
    isTemplateImage() { return this.#template; }
    addRepresentation() {}
  }
  const image = (options, data = new Uint8Array()) => call('native.image', options, data);
  const bytes = value => Buffer.from(value.data.buffer, value.data.byteOffset, value.data.byteLength);
  const empty = () => new NativeImage(Buffer.alloc(0), 0, 0);
  const result = value => new NativeImage(bytes(value), value.width, value.height);
  const decode = data => { try { return result(image({ op: 'decode' }, data)); } catch { return empty(); } };
  const nativeImage = Object.freeze({
    createEmpty: empty,
    createFromBuffer: buffer => buffer?.length ? decode(buffer) : empty(),
    createFromPath(path) { try { return decode(__apps.fs.readFileSync(String(path))); } catch { return empty(); } },
    createFromDataURL(url) { const match = /^data:[^,]*?(;base64)?,(.*)$/s.exec(String(url)); return match ? decode(match[1] ? Buffer.from(match[2], 'base64') : Buffer.from(decodeURIComponent(match[2]))) : empty(); },
    createFromBitmap: (buffer, { width, height }) => result(image({ op: 'fromBitmap', width, height }, buffer)),
    createFromNamedImage: () => empty(),
  });

  const handlers = new Map();
  const protocol = Object.freeze({
    registerSchemesAsPrivileged(schemes) { if (ready()) throw new Error('protocol.registerSchemesAsPrivileged should be called before app is ready'); for (const { scheme } of schemes) if (typeof scheme !== 'string') throw new TypeError('Expected a scheme'); },
    handle(scheme, handler) { if (typeof handler !== 'function') throw new TypeError('Expected a handler'); if (handlers.has(scheme)) throw new Error(`Failed to register protocol: ${scheme}`); handlers.set(scheme, handler); },
    unhandle(scheme) { if (!handlers.delete(scheme)) throw new Error(`Failed to unregister protocol: ${scheme}`); },
    isProtocolHandled: scheme => handlers.has(scheme),
  });
  const handled = input => { const url = typeof input === 'string' ? input : input?.url ?? String(input), scheme = /^([a-z][a-z\d+.-]*):/i.exec(url)?.[1]?.toLowerCase(); return scheme ? handlers.get(scheme) : undefined; };

  const autoUpdater = Object.assign(new EventEmitter(), {
    getFeedURL: () => '', setFeedURL() {}, quitAndInstall() {},
    checkForUpdates() { queueMicrotask(() => autoUpdater.emit('error', new Error('Could not get code signature for running application'))); },
  });

  const desktopCapturer = Object.freeze({ getSources: async () => [] });
  class ClipboardItem {
    #items;
    constructor(items) { this.#items = new Map(Object.entries(items)); }
    get types() { return [...this.#items.keys()]; }
    async getType(type) { const item = await this.#items.get(type); if (item === undefined) throw new DOMException('The type was not found', 'NotFoundError'); return item instanceof Blob ? item : new Blob([item], { type }); }
  }
  const fileIcon = async path => {
    try {
      path = String(path);
      if (__platformAvailable('app.getFileIcon')) return result(image({ op: 'fileIcon', path }));
    } catch {}
    return empty();
  };
  return { nativeImage, protocol, handled, autoUpdater, desktopCapturer, ClipboardItem, fileIcon };
};
