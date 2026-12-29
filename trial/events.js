
{
  const { appendFileSync } = require('node:fs');
  const start = Date.now();
  const say = (what) => appendFileSync(`/tmp/et-events/${process.pid}.txt`, `${Date.now() - start} ${what}\n`);
  for (const name of ['before-quit', 'will-quit', 'quit', 'window-all-closed']) app.on(name, () => say(name));
  process.on('exit', () => say('exit of Node'));
  app.on('browser-window-created', (_, window) => {
    for (const name of ['show', 'hide', 'close', 'closed']) window.on(name, () => say(`  ${name}`));
  });
  if (process.env.LEAVE) app.on('browser-window-created', (_, window) => window.webContents.once('did-finish-load', () => setTimeout(() => (process.env.LEAVE === 'exit' ? app.exit(0) : app.quit()), 100)));
}
