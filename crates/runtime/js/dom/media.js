const imageTypes = /^image\/(png|jpeg|gif|webp|avif|bmp|svg\+xml|x-icon|vnd\.microsoft\.icon)$/i;
// The source of an image and its density. As in Chrome, the smallest density that is at least the device pixel
// ratio wins, or else the largest.
const pickImage = image => {
  let set = image.getAttribute('srcset'),
    sizes = image.getAttribute('sizes'),
    fallback = image.getAttribute('src');
  if (image.parentNode?.localName === 'picture')
    for (const source of image.parentNode.children) {
      if (source === image) break;
      const media = source.getAttribute('media'),
        type = source.getAttribute('type');
      if (
        source.localName !== 'source' ||
        !source.getAttribute('srcset') ||
        (media && !matchMedia(media).matches) ||
        (type && !imageTypes.test(type.split(';')[0].trim()))
      )
        continue;
      set = source.getAttribute('srcset');
      sizes = source.getAttribute('sizes');
      fallback = null;
      break;
    }
  const candidates = [];
  let widths = false,
    size;
  for (let at = 0, text = set ?? ''; at < text.length;) {
    while (at < text.length && /[\s,]/.test(text[at])) at++;
    let end = at;
    while (end < text.length && !/\s/.test(text[end])) end++;
    if (end === at) break;
    let url = text.slice(at, end),
      descriptor = '';
    if (url.endsWith(',')) url = url.replace(/,+$/, '');
    else {
      const comma = text.indexOf(',', end);
      descriptor = text.slice(end, comma < 0 ? text.length : comma).trim();
      end = comma < 0 ? text.length : comma + 1;
    }
    at = end;
    // As in Chrome, a candidate has at most one density or width, and an `h` only beside a width.
    const parts = descriptor ? descriptor.toLowerCase().split(/\s+/) : [],
      kinds = parts.map(part =>
        /^\d+w$/.test(part)
          ? 'w'
          : /^\d+h$/.test(part)
            ? 'h'
            : /^(\d+\.?\d*|\.\d+)(e[+-]?\d+)?x$/.test(part)
              ? 'x'
              : ''
      );
    const value = parseFloat(parts.find((_, i) => kinds[i] !== 'h') ?? '1'),
      kind = kinds.filter(kind => kind !== 'h');
    if (kinds.includes('') || kind.length > 1 || (kinds.includes('h') && kind[0] !== 'w') || !(value > 0))
      continue;
    if (kind[0] === 'w') widths = true;
    candidates.push([
      url,
      kind[0] === 'w' ? value / (size ??= sizes === null ? innerWidth : host('dom.sizes', sizes)) : value
    ]);
  }
  if (fallback && !widths && !candidates.some(candidate => candidate[1] === 1))
    candidates.push([fallback, 1]);
  if (!candidates.length) return [fallback === null ? '' : resolved(fallback), 1];
  candidates.sort((a, b) => a[1] - b[1]);
  const ratio = devicePixelRatio,
    [url, density] = candidates.find(candidate => candidate[1] >= ratio) ?? candidates.at(-1);
  return [resolved(url), density];
};
class HTMLImageElement extends HTMLElement {
  get naturalWidth() {
    return Math.floor((this._dimensions?.[0] ?? 0) / this._density);
  }
  get naturalHeight() {
    return Math.floor((this._dimensions?.[1] ?? 0) / this._density);
  }
  get width() {
    return Number(this.getAttribute('width') ?? this.naturalWidth);
  }
  set width(value) {
    this.setAttribute('width', value);
  }
  get height() {
    return Number(this.getAttribute('height') ?? this.naturalHeight);
  }
  set height(value) {
    this.setAttribute('height', value);
  }
  get complete() {
    return this._complete ?? !(this.src || this.srcset);
  }
  get currentSrc() {
    return this._source ?? '';
  }
  setAttribute(name, value) {
    super.setAttribute(name, value);
    if (name === 'src' || name === 'srcset' || name === 'sizes') this._loadImage();
  }
  removeAttribute(name) {
    super.removeAttribute(name);
    if (name === 'src' || name === 'srcset' || name === 'sizes') this._loadImage();
  }
  // As in Chrome, the image chooses its source in a microtask, so changes in one task start one load.
  _loadImage() {
    if (this._decodedSource && !(this._bits & 32)) {
      const [source, density] = pickImage(this);
      if (
        source === this._decodedSource &&
        density !== this._density &&
        call('dom.imageDensity', this._id, density)
      ) {
        this._density = density;
        this._densitySource = source;
      }
    }
    this._complete = false;
    if (this._bits & 32) flag(this, 32, false);
    if (this._queued) return;
    this._queued = true;
    (this._loading = Promise.resolve().then(() => {
      this._queued = false;
      return this._update();
    })).catch(() => {});
  }
  _update() {
    const cached = this._densitySource;
    this._densitySource = undefined;
    const [source, density] = pickImage(this),
      load = (this._load = {}),
      current = () => this._load === load && this._source === source;
    if (source === cached && density === this._density) {
      this._complete = true;
      dispatch(this, new Event('load'));
      return;
    }
    this._decodedSource = undefined;
    this._source = source;
    this._density = density;
    if (!source) {
      this._complete = true;
      return;
    }
    const loading = (async () => {
      const data = await resource(source, 'Image');
      if (!current()) return;
      const result = await decode(this, data, density);
      if (!current()) return;
      if (typeof result === 'string') throw new Error(result);
      this._decodedSource = source;
      this._dimensions = result;
      this._complete = true;
      dispatch(this, new Event('load'));
    })();
    loading.catch(() => {
      if (current()) {
        this._complete = true;
        flag(this, 32, true);
        dispatch(this, new Event('error'));
      }
    });
    return loading;
  }
  decode() {
    if (!this._loading && (this.src || this.srcset)) this._loadImage();
    return this._loading ?? Promise.resolve();
  }
}
HTMLImageElement.prototype._density = 1;
const resource = async (source, kind) => {
  if (source.startsWith('data:')) {
    const comma = source.indexOf(','),
      payload = source.slice(comma + 1);
    return source.slice(0, comma).endsWith(';base64')
      ? Uint8Array.fromBase64(payload)
      : new TextEncoder().encode(decodeURIComponent(payload));
  }
  if (/^(apps|file):$/.test(new URL(source, globalThis.location?.href).protocol)) return source;
  const response = await fetch(source);
  if (!response.ok) throw new Error(`${kind} request failed: ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
};
const decode = (node, data, density = 1) =>
  new Promise(resolve =>
    decodes.set(
      call(typeof data === 'string' ? 'dom.imageURL' : 'dom.image', node._id, data, density),
      resolve
    )
  );
const decodes = new Map();
internal.__appsDecoded = () => {
  if (decodes.size)
    for (const [request, result] of host('dom.decoded')) {
      decodes.get(request)?.(result);
      decodes.delete(request);
    }
  if (placeholders)
    for (const [node, width, height] of call('dom.frames')) {
      const canvas = wrap(node);
      if (canvas.width !== width) canvas.setAttribute('width', width);
      if (canvas.height !== height) canvas.setAttribute('height', height);
    }
};
internal.__appsImages = (root = document) => {
  find(root._m, rec => {
    if (rec.tag === 'img' && (rec.attrs.has('src') || rec.attrs.has('srcset'))) {
      const image = of(rec);
      if (!image._loading) image._loadImage?.();
    } else if ((rec.tag === 'video' || rec.tag === 'audio') && !of(rec)._network) of(rec)._select();
    else if (rec.tag === 'link' && rec.attrs.has('href')) of(rec)._loadSheet(true);
    return false;
  });
};
// Retain playing media after page code drops it, as browsers do.
const players = new Map(),
  playing = new Set(),
  mediaFeature = globalThis.__appsMedia;
// Node ids can come back, so a collected element closes its player only when no live element has the id.
const released = new FinalizationRegistry(id => {
  if (!players.get(id)?.deref()) {
    players.delete(id);
    call('media.close', id);
  }
});
delete globalThis.__appsMedia;
const [PLAY, PAUSE, SEEK, VOLUME, MUTED, SPEED] = [0, 1, 2, 3, 4, 5];
const control = (el, op, value = 0) => {
  if (el._open) call('media.control', el._id, op, +value);
};
// Without the media feature, the built-in player plays only PCM WAV in <audio>.
const mediaTypes = mediaFeature
    ? /^(video|audio)\/(mp4|webm|ogg|quicktime|x-matroska|mpeg|mp3|x-m4a|aac|flac|x-flac|wav|wave|x-wav)$/
    : /^audio\/(wav|wave|x-wav)$/,
  mediaCodecs = mediaFeature
    ? /^(avc[13]|hvc1|hev1|vp8|vp9|vp09|av01|mp4a|mp3|opus|vorbis|flac|alac|1)(\.|$)/
    : /^1$/;
internal.__appsMediaPoll = () => {
  if (!players.size) return;
  for (const el of playing) if (el._connected && !el.isConnected) el.pause();
  for (const [id, kind, ...values] of call('media.poll')) {
    const el = players.get(id)?.deref();
    if (el?._open) el._event(kind, values);
    else players.delete(id);
  }
};
class TimeRanges {
  constructor(ranges = []) {
    this._ranges = ranges;
  }
  get length() {
    return this._ranges.length;
  }
  start(i) {
    return this._range(i)[0];
  }
  end(i) {
    return this._range(i)[1];
  }
  _range(i) {
    const range = this._ranges[i];
    if (!range) throw new DOMException('Index out of range', 'IndexSizeError');
    return range;
  }
}
class MediaError {
  constructor(code, message) {
    this.code = code;
    this.message = message;
  }
}
Object.assign(MediaError, {
  MEDIA_ERR_ABORTED: 1,
  MEDIA_ERR_NETWORK: 2,
  MEDIA_ERR_DECODE: 3,
  MEDIA_ERR_SRC_NOT_SUPPORTED: 4
});
class HTMLMediaElement extends HTMLElement {
  get paused() {
    return this._paused ?? true;
  }
  get ended() {
    return !!this._ended;
  }
  get seeking() {
    return !!this._seeking;
  }
  get readyState() {
    return this._ready ?? 0;
  }
  get networkState() {
    return this._network ?? 0;
  }
  get error() {
    return this._error ?? null;
  }
  get duration() {
    return this._duration ?? NaN;
  }
  get currentSrc() {
    return this._source ?? '';
  }
  get currentTime() {
    if (!this._open || !this._ready) return this._time ?? 0;
    const time = call('media.time', this._id);
    return this._duration < time ? this._duration : time;
  }
  set currentTime(value) {
    value = +value;
    if (!Number.isFinite(value)) throw new TypeError('The provided double value is non-finite.');
    this._seek(value);
  }
  fastSeek(time) {
    this.currentTime = time;
  }
  get volume() {
    return this._volume ?? 1;
  }
  set volume(value) {
    value = +value;
    if (!(value >= 0 && value <= 1))
      throw new DOMException('The volume must be between 0 and 1', 'IndexSizeError');
    if (value === this.volume) return;
    this._volume = value;
    control(this, VOLUME, value);
    this._fire('volumechange');
  }
  get muted() {
    return this._muted ?? this.hasAttribute('muted');
  }
  set muted(value) {
    value = !!value;
    if (value === this.muted) return;
    this._muted = value;
    control(this, MUTED, value);
    this._fire('volumechange');
  }
  get playbackRate() {
    return this._rate ?? 1;
  }
  set playbackRate(value) {
    value = +value;
    if (!(value >= 0.0625 && value <= 16))
      throw new DOMException('The playback rate is not supported', 'NotSupportedError');
    if (value === this.playbackRate) return;
    this._rate = value;
    control(this, SPEED, value);
    this._fire('ratechange');
  }
  get defaultPlaybackRate() {
    return this._defaultRate ?? 1;
  }
  set defaultPlaybackRate(value) {
    this._defaultRate = +value;
    this._fire('ratechange');
  }
  get preservesPitch() {
    return false;
  }
  set preservesPitch(value) {}
  get preload() {
    const value = this.getAttribute('preload')?.toLowerCase();
    return value === undefined ? 'metadata' : value === 'none' || value === 'metadata' ? value : 'auto';
  }
  set preload(value) {
    this.setAttribute('preload', value);
  }
  get buffered() {
    return new TimeRanges(this._ready ? [[0, this.duration]] : []);
  }
  get seekable() {
    return this.buffered;
  }
  get played() {
    return new TimeRanges();
  }
  get srcObject() {
    return null;
  }
  set srcObject(value) {
    if (value !== null) throw new DOMException('Media streams are not supported', 'NotSupportedError');
  }
  canPlayType(type) {
    if (!this._enabled) return '';
    const [mime, ...params] = String(type)
        .toLowerCase()
        .split(';')
        .map(part => part.trim()),
      codecs = params
        .find(part => part.startsWith('codecs='))
        ?.slice(7)
        .replace(/"/g, '');
    return !mediaTypes.test(mime)
      ? ''
      : codecs === undefined
        ? 'maybe'
        : codecs.split(',').every(codec => mediaCodecs.test(codec.trim()))
          ? 'probably'
          : '';
  }
  get _enabled() {
    return mediaFeature || this.localName === 'audio';
  }
  setAttribute(name, value) {
    super.setAttribute(name, value);
    if (name === 'src') this._select();
    else if (name === 'poster') this._poster();
  }
  insertBefore(child, before) {
    const node = super.insertBefore(child, before);
    if (!this._network) this._select();
    return node;
  }
  load() {
    this._select(true);
  }
  play() {
    if (this._error?.code === 4)
      return Promise.reject(new DOMException(this._error.message, 'NotSupportedError'));
    if (!this._open && this._network !== 2) this._select(true);
    if (this._ended) this._seek(0);
    const promise = new Promise((resolve, reject) => (this._plays ??= []).push([resolve, reject]));
    if (this.paused) {
      this._paused = false;
      this._connected = this.isConnected;
      playing.add(this);
      control(this, PLAY);
      this._fire('play');
      if (this._ready > 2) this._fire('playing');
    }
    if (this._ready > 2) this._settle();
    return promise;
  }
  pause() {
    if (this.paused) return;
    this._paused = true;
    playing.delete(this);
    control(this, PAUSE);
    this._fire('timeupdate');
    this._fire('pause');
    this._settle(new DOMException('The play() request was interrupted by a call to pause()', 'AbortError'));
  }
  _fire(type) {
    setTimeout(() => dispatch(this, new Event(type)), 0);
  }
  _settle(error) {
    const plays = this._plays ?? [];
    this._plays = [];
    for (const [resolve, reject] of plays) error ? reject(error) : resolve();
  }
  _fail(code, message) {
    this._error = new MediaError(code, message);
    if (code === 4) this._network = 3;
    playing.delete(this);
    this._fire('error');
    this._settle(new DOMException(message, 'NotSupportedError'));
  }
  _seek(time) {
    if (!this._open || !this._ready) {
      this._time = time;
      return;
    }
    time = Math.max(0, Math.min(time, this._duration));
    this._seeking = true;
    this._ended = false;
    control(this, SEEK, time);
    this._fire('seeking');
  }
  _poster() {
    const source = this.getAttribute('poster'),
      token = (this._posterToken = {});
    if (this.localName === 'video' && source && !(this._ready > 1))
      resource(resolved(source), 'Poster')
        .then(data => this._posterToken === token && decode(this, data))
        .catch(() => {});
  }
  _select(force = false) {
    const element =
      this.getAttribute('src') === null
        ? this._m.kids
            .map(of)
            .find(
              child =>
                child.localName === 'source' &&
                child.hasAttribute('src') &&
                (!child.type || this.canPlayType(child.type))
            )
        : this;
    if (!element && !this._network) return;
    this._close();
    const token = (this._token = {});
    if (this._network) this._fire('emptied');
    if (!this.paused) {
      this._paused = true;
      playing.delete(this);
      this._fire('pause');
    }
    this._settle(new DOMException('The play() request was interrupted by a new load request', 'AbortError'));
    Object.assign(this, {
      _ready: 0,
      _time: 0,
      _seeking: false,
      _ended: false,
      _error: null,
      _duration: NaN,
      _size: null,
      _source: element?.src ?? '',
      _network: element ? 2 : 0
    });
    this._poster();
    if (!element) return;
    this._fire('loadstart');
    if (!this._enabled)
      return this._fail(4, 'The media feature is disabled. Add "media" to "features" in package.json');
    if (!this._source) return this._fail(4, 'The media has no source');
    if (this.preload === 'none' && !this.autoplay && !force) {
      this._network = 1;
      this._fire('suspend');
      return;
    }
    resource(this._source, 'Media')
      .then(data => {
        if (this._token !== token) return;
        call('media.open', this._id, data, this.localName === 'video');
        if (!players.has(this._id)) released.register(this, this._id);
        this._open = true;
        players.set(this._id, new WeakRef(this));
        if (this.volume !== 1) control(this, VOLUME, this.volume);
        if (this.muted) control(this, MUTED, 1);
        if (this.playbackRate !== 1) control(this, SPEED, this.playbackRate);
        if (this.autoplay && this.paused) this.play().catch(() => {});
        else if (!this.paused) control(this, PLAY);
      })
      .catch(error => {
        if (this._token === token) this._fail(4, error.message);
      });
  }
  // Frees the native player and its thread. A later play() or load() opens it again.
  _close() {
    this._token = null;
    if (this._open) {
      this._open = false;
      call('media.close', this._id);
    }
  }
  _event(kind, values) {
    if (kind === 'meta') {
      const [duration, width, height] = values;
      this._duration = duration ?? Infinity;
      this._size = [width, height];
      this._ready = 1;
      this._fire('durationchange');
      if (width) this._fire('resize');
      this._fire('loadedmetadata');
      if (this._time) {
        const time = this._time;
        this._time = 0;
        this._seek(time);
      }
    } else if (kind === 'loaded' || kind === 'seeked') {
      const first = this._ready < 2;
      this._ready = 4;
      this._network = 1;
      if (this._seeking) {
        this._seeking = false;
        this._fire('timeupdate');
        this._fire('seeked');
      }
      if (first) {
        this._fire('loadeddata');
        this._fire('canplay');
        this._fire('canplaythrough');
        if (!this.paused) this._fire('playing');
      }
      if (!this.paused) this._settle();
    } else if (kind === 'time') this._fire('timeupdate');
    else if (kind === 'ended') {
      if (this.loop) {
        this._seek(0);
        control(this, PLAY);
        return;
      }
      this._ended = true;
      this._paused = true;
      playing.delete(this);
      this._fire('timeupdate');
      this._fire('pause');
      this._fire('ended');
    } else if (kind === 'error') this._fail(values[0], values[1]);
  }
}
for (const [key, value] of Object.entries({
  NETWORK_EMPTY: 0,
  NETWORK_IDLE: 1,
  NETWORK_LOADING: 2,
  NETWORK_NO_SOURCE: 3,
  HAVE_NOTHING: 0,
  HAVE_METADATA: 1,
  HAVE_CURRENT_DATA: 2,
  HAVE_FUTURE_DATA: 3,
  HAVE_ENOUGH_DATA: 4
}))
  HTMLMediaElement[key] = HTMLMediaElement.prototype[key] = value;
for (const [name, attribute] of [
  ['autoplay', 'autoplay'],
  ['controls', 'controls'],
  ['loop', 'loop'],
  ['defaultMuted', 'muted']
])
  Object.defineProperty(HTMLMediaElement.prototype, name, {
    configurable: true,
    get() {
      return this.hasAttribute(attribute);
    },
    set(value) {
      this.toggleAttribute(attribute, !!value);
    }
  });
class HTMLVideoElement extends HTMLMediaElement {
  get videoWidth() {
    return this._size?.[0] ?? 0;
  }
  get videoHeight() {
    return this._size?.[1] ?? 0;
  }
  get width() {
    return Number(this.getAttribute('width') ?? 0);
  }
  set width(value) {
    this.setAttribute('width', value);
  }
  get height() {
    return Number(this.getAttribute('height') ?? 0);
  }
  set height(value) {
    this.setAttribute('height', value);
  }
  get poster() {
    const value = this.getAttribute('poster');
    return value ? resolved(value) : '';
  }
  set poster(value) {
    this.setAttribute('poster', value);
  }
  get playsInline() {
    return this.hasAttribute('playsinline');
  }
  set playsInline(value) {
    this.toggleAttribute('playsinline', !!value);
  }
}
class HTMLAudioElement extends HTMLMediaElement {}
function Audio(src) {
  const audio = document.createElement('audio');
  audio.preload = 'auto';
  if (src !== undefined) audio.src = src;
  return audio;
}
Audio.prototype = HTMLAudioElement.prototype;
