
{
  const { appendFileSync } = require('node:fs');
  const start = Date.now();
  const say = (what) => appendFileSync(`/tmp/et-events/${process.pid}.txt`, `${Date.now() - start} ${what}\n`);
  for (const name of ['before-quit', 'will-quit', 'quit', 'window-all-closed', 'did-resign-active']) app.on(name, () => say(name));
  app.on('browser-window-created', (_, window) => {
    say('window');
    for (const name of ['show', 'hide', 'close', 'closed', 'minimize']) window.on(name, () => say(`  ${name}`));
  });
  process.on('uncaughtExceptionMonitor', (error) => say(`threw ${error.stack}`));
}
