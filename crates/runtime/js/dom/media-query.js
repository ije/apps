const mediaQueries = new Set();
let mediaViewport = '';
class MediaQueryListEvent extends Event {
  constructor(type, options = {}) {
    super(type, options);
    this.media = String(options.media ?? '');
    this.matches = !!options.matches;
  }
}
class MediaQueryList extends EventTarget {
  constructor(media) {
    super();
    this._media = String(media);
    this._matches = this.matches;
    mediaQueries.add(new WeakRef(this));
  }
  get media() {
    return this._media;
  }
  get matches() {
    return host('dom.mediaMatches', this.media);
  }
  addListener(callback) {
    this.addEventListener('change', callback);
  }
  removeListener(callback) {
    this.removeEventListener('change', callback);
  }
}
Object.assign(globalThis, {
  MediaQueryList,
  MediaQueryListEvent,
  matchMedia: query => new MediaQueryList(query)
});
internal.__appsHandlers(MediaQueryList.prototype, ['change']);
