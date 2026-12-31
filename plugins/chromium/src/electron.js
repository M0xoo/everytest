(isHidden) => {
  const early = Date.now();
  const { createRequire } = process.getBuiltinModule?.('module') ?? process.mainModule.require('module');
  const electron = createRequire(process.execPath)('electron');
  const { app } = electron;
  const log = (line) =>
    (process.getBuiltinModule?.('fs') ?? process.mainModule.require('fs')).appendFileSync('/tmp/startlog.txt', `${Date.now()}.0   app: ${line}\n`);
  (process.getBuiltinModule?.('fs') ?? process.mainModule.require('fs')).appendFileSync('/tmp/startlog.txt', `${early}.0   app: prelude\n`);
  log('electron loaded');
  app.on('browser-window-created', () => log('window created'));
  app.on('web-contents-created', (_, contents) => contents.on('did-finish-load', () => log('page loaded')));
  process.on('exit', () => log('exit'));

  // The app must not see what we started it with.
  const ours = ['--inspect-brk=0', '--remote-debugging-port=0', '--no-sandbox'];
  while (ours.includes(process.argv[1])) process.argv.splice(1, 1);

  // Nothing opens a window before the test can hear of it.
  let isBegun = false;
  let ready;
  let begin;
  const begun = new Promise((resolve) => (begin = resolve));
  const { emit, isReady, whenReady } = app;
  app.emit = function (event, ...given) {
    if (event !== 'ready' || isBegun) return emit.call(this, event, ...given);
    ready = given;
    log('ready, held back');
    return true;
  };
  app.isReady = () => isBegun && isReady.call(app);
  app.whenReady = () => begun.then(() => whenReady.call(app));
  const start = () => {
    log('may begin');
    isBegun = true;
    Object.assign(app, { emit, isReady, whenReady });
    if (ready) app.emit('ready', ...ready);
    begin();
  };
  globalThis[Symbol.for('everytest')] = { electron, start };
  if (!isHidden) return;
  log('ready is held');

  // Until when a window comes back when macOS takes it away.
  const settling = new Map();
  for (const flag of ['renderer-backgrounding', 'background-timer-throttling', 'backgrounding-occluded-windows']) {
    app.commandLine.appendSwitch(`disable-${flag}`);
  }
  if (process.platform === 'darwin') {
    // It gets neither an icon in the Dock nor the focus.
    app.setActivationPolicy('prohibited');
    app.setActivationPolicy = () => {};
    app.dock.show = async () => {};
    const hide = app.hide.bind(app);
    app.hide = () => {
      settling.clear();
      hide();
    };
  }
  log('flags');
  app.focus = () => {};
  electron.Menu.prototype.popup = () => {};
  electron.Notification.prototype.show = function () {
    this.emit('show', {});
  };
  electron.dialog.showErrorBox = (title, content) => console.error(`${title}: ${content}`);
  for (const name of Object.keys(electron.dialog).filter((name) => name.startsWith('show') && name !== 'showErrorBox')) {
    const refuse = () => {
      throw new Error(`dialog.${name}() waits for somebody at the screen; replace it in the test with electronApp.evaluate()`);
    };
    electron.dialog[name] = name.endsWith('Sync') ? refuse : async () => refuse();
  }

  log('dialogs, menu, notification');
  // Windows are open but cannot be seen, except on Linux, and the last one to come to the front passes for the focused one.
  const { BrowserWindow } = electron;
  let front = [];
  const raise = (window) => (front = [...front.filter((other) => other !== window), window]);
  BrowserWindow.getFocusedWindow = () => front.at(-1) ?? null;
  app.prependListener('browser-window-created', (_, window) => {
    // Linux would not draw it, and pictures of it would never come.
    if (process.platform !== 'linux') {
      let opacity = 1;
      window.setOpacity(0);
      window.setOpacity = (wanted) => (opacity = wanted);
      window.getOpacity = () => opacity;
    }
    window.setIgnoreMouseEvents(true);
    if (process.platform === 'darwin') window.setHiddenInMissionControl(true);
    else window.setSkipTaskbar(true);
    window.setIgnoreMouseEvents = () => {};
    const drop = () => (front = front.filter((other) => other !== window));
    window.on('closed', () => {
      drop();
      settling.delete(window);
    });
    window.isFocused = () => front.at(-1) === window;
    window.focus = () => {
      if (window.isVisible()) raise(window);
    };
    // macOS takes away what a program shows before it has settled, and says that a window hides when another covers it.
    const [isVisible, showInactive] = [window.isVisible.bind(window), window.showInactive.bind(window)];
    const look = () => {
      if (!settling.has(window)) return;
      if (!isVisible()) showInactive();
      if (Date.now() < settling.get(window)) setTimeout(look, 20);
      else settling.delete(window);
    };
    const keep = () => {
      if (process.platform !== 'darwin') return;
      const isKept = settling.has(window);
      settling.set(window, Date.now() + 1000);
      if (!isKept) look();
    };
    window.on('hide', () => {
      if (!window.isVisible()) drop();
    });
    window.isVisible = () => settling.has(window) || isVisible();
    window.showInactive = () => {
      showInactive();
      keep();
    };
    window.show = () => {
      window.showInactive();
      raise(window);
    };
    for (const name of ['hide', 'minimize']) {
      const away = window[name].bind(window);
      window[name] = () => {
        settling.delete(window);
        away();
      };
    }
    // Before macOS has its turn: later nobody can tell which of the two hid it.
    queueMicrotask(() => {
      if (window.isDestroyed() || !isVisible()) return;
      raise(window);
      keep();
    });
  });
  log('prelude over');
}
