const webviewRefs = new Set(),
  attachedWebviews = new Map(),
  webviewReplies = new Map();
let nextWebviewReply = 0;
const webviewCall = (guest, data) => call('dom.open', 'webview', 'call', guest, data);
class HTMLWebViewElement extends HTMLElement {
  _guest = null;
  _bounds = '';
  _src = null;
  constructor(...args) {
    super(...args);
    webviewRefs.add(new WeakRef(this));
    host('dom.requestFrame');
  }
  #call(method, ...args) {
    return this._guest === null ? null : webviewCall(this._guest, { method, args });
  }
  #promise(method, ...args) {
    if (this._guest === null) return Promise.reject(new Error('The WebView must be attached to the DOM'));
    return new Promise((resolve, reject) => {
      const reply = ++nextWebviewReply;
      webviewReplies.set(reply, [resolve, reject]);
      webviewCall(this._guest, { method, args, reply });
    });
  }
  get src() {
    return this.getAttribute('src') ?? '';
  }
  set src(value) {
    this.setAttribute('src', value);
  }
  get partition() {
    return this.getAttribute('partition') ?? '';
  }
  set partition(value) {
    this.setAttribute('partition', value);
  }
  getWebContentsId() {
    if (this._guest === null) throw new Error('The WebView must be attached to the DOM');
    return this._guest;
  }
  loadURL(url) {
    return this.#promise('loadURL', String(url));
  }
  getURL() {
    return this.#call('getURL') ?? '';
  }
  getTitle() {
    return this.#call('getTitle') ?? '';
  }
  isLoading() {
    return !!this.#call('isLoading');
  }
  isLoadingMainFrame() {
    return !!this.#call('isLoading');
  }
  canGoBack() {
    return !!this.#call('canGoBack');
  }
  canGoForward() {
    return !!this.#call('canGoForward');
  }
  goBack() {
    this.#call('goBack');
  }
  goForward() {
    this.#call('goForward');
  }
  reload() {
    this.#call('reload');
  }
  reloadIgnoringCache() {
    this.#call('reload');
  }
  stop() {
    this.#call('stop');
  }
  focus() {
    this.#call('focus');
  }
  openDevTools() {
    this.#call('openDevTools');
  }
  closeDevTools() {}
  isDevToolsOpened() {
    return false;
  }
  setZoomFactor(value) {
    this.#call('setZoomFactor', value);
  }
  getZoomFactor() {
    return this.#call('getZoomFactor') ?? 1;
  }
  setZoomLevel(value) {
    this.#call('setZoomLevel', value);
  }
  getZoomLevel() {
    return this.#call('getZoomLevel') ?? 0;
  }
  executeJavaScript(code) {
    return this.#promise('executeJavaScript', String(code));
  }
  insertCSS(css) {
    return this.#promise('insertCSS', String(css));
  }
  getUserAgent() {
    return this.#call('getUserAgent') ?? navigator.userAgent;
  }
}
globalThis.HTMLWebViewElement = HTMLWebViewElement;
htmlTypes.set('webview', HTMLWebViewElement);
// A `<terminal>` element shows the terminal of its session, which a preload script creates.
const terminalMods = event =>
  (event.shiftKey ? 1 : 0) | (event.ctrlKey ? 2 : 0) | (event.altKey ? 4 : 0) | (event.metaKey ? 8 : 0);
const terminalMouse = (session, kind, button, data) =>
  call(
    'terminal.mouse',
    session,
    kind,
    button,
    terminalMods(data),
    data.clientX,
    data.clientY,
    !!(data.buttons & 1)
  );
let terminalDrag = null;
class HTMLTerminalElement extends HTMLElement {
  _preedit = '';
  get session() {
    return terminalOf(this) ? terminalSessions.get(this) : null;
  }
  set session(value) {
    value ??= null;
    const id = value && terminalSession?.(value);
    if (id === undefined) throw new TypeError('Expected a terminal session');
    call('terminal.attach', this._id, id);
    terminalViews.delete(terminalSessions.get(this));
    terminalSessions.delete(this);
    if (!value) return;
    // A session shows in one element.
    terminalSessions.delete(terminalViews.get(value));
    terminalViews.set(value, this);
    terminalSessions.set(this, value);
  }
}
globalThis.HTMLTerminalElement = HTMLTerminalElement;
htmlTypes.set('terminal', HTMLTerminalElement);
internal.__appsWebviewEvent = (id, name, detail) =>
  attachedWebviews.get(id)?.dispatchEvent(Object.assign(new Event(name), detail));
internal.__appsWebviewReply = (id, value, error) => {
  const reply = webviewReplies.get(id);
  webviewReplies.delete(id);
  if (error === null) reply?.[0](value);
  else reply?.[1](new Error(error));
};
internal.__appsMediaChanged = () => {
  if (!mediaQueries.size) return;
  const viewport = host('dom.viewport').slice(0, 4).join(':');
  if (viewport === mediaViewport) return;
  mediaViewport = viewport;
  for (const reference of mediaQueries) {
    const query = reference.deref();
    if (!query) {
      mediaQueries.delete(reference);
      continue;
    }
    const matches = query.matches;
    if (matches === query._matches) continue;
    query._matches = matches;
    query.dispatchEvent(new MediaQueryListEvent('change', { media: query.media, matches }));
  }
};
