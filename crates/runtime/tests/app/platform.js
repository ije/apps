(async () => {
  const { app, BrowserWindow, dialog, Notification, Menu, safeStorage } = __apps;
  const os = process.platform;
  const check = (ok, message) => { if (!ok) throw Error(message); };
  const message = name => name + '() is not supported on ' + os;
  const throws = (fn, expected) => {
    try { fn(); } catch (error) { check(error instanceof Error && error.message === expected, String(error)); return; }
    throw Error('Expected ' + expected);
  };
  __appsEvent('ready');
  const win = new BrowserWindow({ show: false });
  check(('dock' in app) === (os === 'darwin'), 'app.dock');
  check(Notification.isSupported() === (os === 'darwin'), 'Notification.isSupported');
  throws(() => dialog.showMessageBoxSync({ title: 42 }), 'Expected text option: title');
  if (os === 'darwin') return;
  const menu = new Menu();
  Menu.setApplicationMenu(menu);
  check(Menu.getApplicationMenu() === menu, 'Menu state');
  check(app.requestSingleInstanceLock() && app.hasSingleInstanceLock(), 'Lock state');
  app.releaseSingleInstanceLock();
  check(!app.hasSingleInstanceLock() && !app.setAsDefaultProtocolClient('item9'), 'Release and protocol client');
  throws(() => safeStorage.decryptString(1), 'Expected encrypted bytes');
  throws(() => dialog.showMessageBoxSync({}), message('dialog.showMessageBoxSync'));
  throws(() => dialog.showErrorBox('test', 'error'), message('dialog.showErrorBox'));
  const promise = dialog.showMessageBox({});
  check(promise instanceof Promise, 'Expected a promise');
  check(await promise.then(() => false, error => error instanceof Error && error.message === message('dialog.showMessageBox')), 'Message box rejection');
  const notification = new Notification({ title: 'test' });
  let failed = false;
  const failure = new Promise(resolve => notification.once('failed', (_, error) => { failed = true; resolve(error); }));
  notification.show();
  check(!failed && await failure === message('Notification.show'), 'Notification failure event');
  let conversions = 0;
  check((await app.getFileIcon({ toString() { ++conversions; return 'missing'; } })).isEmpty() && conversions === 1, 'File icon fallback');
  if (os === 'win32') {
    __apps.nativeTheme.themeSource = 'dark';
    check(__apps.nativeTheme.shouldUseDarkColors && __apps.nativeTheme.themeSource === 'dark', 'Theme fallback');
    let failure;
    try { __apps.utilityProcess.fork('probe.js'); } catch (error) { failure = error; }
    check(failure?.code === 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM' && failure.message === message('utilityProcess.fork'), 'Utility process error');
    throws(() => win.setOpacity(0.5), message('BrowserWindow.setOpacity'));
    throws(() => __apps.clipboard.readRTF(), message('clipboard.readRTF'));
    throws(() => __apps.clipboard.writeText('test'), message('clipboard.writeText'));
  } else {
    win.setOpacity(0.5);
    check(win.getOpacity() === 1, 'Linux opacity');
    const bounds = win.getBounds();
    win.setBounds({ ...bounds, width: bounds.width + 8 });
    const resized = win.getBounds();
    check(resized.width === bounds.width + 8, 'Resize at the same position');
    throws(() => win.setBounds({ x: resized.x + 10 }), message('BrowserWindow.setBounds'));
    throws(() => win.setPosition(resized.x + 10, resized.y), message('BrowserWindow.setPosition'));
    const content = win.getContentBounds();
    throws(() => win.setContentBounds({ y: content.y + 10 }), message('BrowserWindow.setContentBounds'));
    check(JSON.stringify(win.getBounds()) === JSON.stringify(resized), 'Failed move changed bounds');
  }
})().then(() => globalThis.platformResult = 'ok', error => globalThis.platformResult = String(error) + '\n' + error.stack);
