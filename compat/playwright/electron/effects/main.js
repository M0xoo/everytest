
// Added by compare.mjs: every process of the app writes down what happens in it.
{
  const note = (line) => process.env.ALONE && fs.appendFileSync('/tmp/alonelog.txt', `${Date.now()}.0 ${line}\n`);
  note('main.js over');
  app.on('ready', () => note('ready'));
  app.on('browser-window-created', (_, window) => {
    note('window created');
    window.webContents.once('did-finish-load', () => note('page loaded'));
  });
  process.on('exit', () => note('exit'));
  const tell = (line) => process.env.EFFECTS && fs.appendFileSync(path.join(process.env.EFFECTS, `${process.pid}.log`), `${line}\n`);
  ipcMain.on('effect', (event, line) => {
    tell(line);
    event.returnValue = null;
  });
  app.on('browser-window-created', (_, window) => {
    tell('window opened');
    if (process.env.ALONE) window.webContents.once('did-finish-load', () => app.quit());
  });
  app.whenReady().then(() => {
    const { click } = Menu.getApplicationMenu().getMenuItemById('clear');
    Menu.getApplicationMenu().getMenuItemById('clear').click = (...given) => {
      tell('menu Clear');
      return click(...given);
    };
  });
}
