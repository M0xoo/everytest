(isHidden) => {
  const { createRequire } = process.getBuiltinModule?.('module') ?? process.mainModule.require('module');
  const electron = createRequire(process.execPath)('electron');
  const { app } = electron;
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
    return true;
  };
  app.isReady = () => isBegun && isReady.call(app);
  app.whenReady = () => begun.then(() => whenReady.call(app));
  const start = () => {
    isBegun = true;
    Object.assign(app, { emit, isReady, whenReady });
    if (ready) app.emit('ready', ...ready);
    begin();
  };
  globalThis[Symbol.for('everytest')] = { electron, start };
  if (!isHidden) return;

  for (const flag of ['renderer-backgrounding', 'background-timer-throttling', 'backgrounding-occluded-windows']) {
    app.commandLine.appendSwitch(`disable-${flag}`);
  }
  if (process.platform === 'darwin') {
    // It gets neither an icon in the Dock nor the focus.
    app.setActivationPolicy('prohibited');
    app.setActivationPolicy = () => {};
    app.dock.show = async () => {};
  }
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

  // Windows are open but cannot be seen, except on Linux, and the last one to come to the front passes for the focused one.
  const { BrowserWindow } = electron;
  let front = [];
  const raise = (window) => (front = [...front.filter((other) => other !== window), window]);
  BrowserWindow.getFocusedWindow = () => front.at(-1) ?? null;
  app.prependListener('browser-window-created', (_, window) => {
    const began = performance.now();
    const log = (globalThis.LOG ??= []);
    const native = window.isVisible.bind(window);
    const note = (what) => log.push(`${(performance.now() - began).toFixed(1)} ${what} ${window.isDestroyed() ? 'gone' : native()} front=${front.includes(window)}`);
    globalThis.NOTE = note;
    note('created');
    for (const event of ['show', 'hide', 'ready-to-show', 'focus', 'blur', 'minimize']) window.prependListener(event, () => note(event));
    let last;
    const sample = setInterval(() => {
      if (window.isDestroyed()) return clearInterval(sample);
      const now = native();
      if (now !== last) note('sample');
      last = now;
    }, 1);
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
    window.on('hide', drop);
    window.on('closed', drop);
    window.isFocused = () => front.at(-1) === window;
    window.focus = () => {
      if (window.isVisible()) raise(window);
    };
    window.show = () => {
      window.showInactive();
      raise(window);
    };
    setImmediate(() => {
      note('immediate');
      if (window.isDestroyed() || !window.isVisible()) return;
      raise(window);
      // macOS takes away what a program shows before it has settled.
      const end = Date.now() + 1000;
      const look = () => {
        if (window.isDestroyed() || !front.includes(window)) return;
        if (!window.isVisible()) { note('again'); window.showInactive(); note('shown'); }
        else if (Date.now() < end) setTimeout(look, 20);
      };
      if (process.platform === 'darwin') look();
    });
  });
}
