
// Added by compare.mjs: tells the main process what happens in the page, whoever makes it happen.
{
  const tell = (line) => ipcRenderer.sendSync('effect', line);
  const name = ({ id, placeholder, textContent, tagName }) => id || placeholder || textContent?.trim().slice(0, 40) || tagName;
  const on = (event, line) =>
    addEventListener(event, (event) => tell(line(event) + (event.isTrusted ? '' : ' by a script')), { capture: true });
  for (const event of ['click', 'dblclick', 'contextmenu']) on(event, ({ button, detail, target }) => `${event} ${button} ${detail} on ${name(target)}`);
  on('keydown', ({ key, code, repeat, target }) => `key ${key} ${code}${repeat ? ' again' : ''} on ${name(target)}`);
  on('change', ({ target }) => `changed ${name(target)} to ${target.type === 'checkbox' ? target.checked : target.value}`);
  on('drop', ({ dataTransfer, target }) => `drop ${dataTransfer.getData('text')} on ${name(target)}`);
  // Only where these end counts, not how many steps they take: compare.mjs keeps the last of those that follow each other.
  on('input', ({ target }) => `text of ${name(target)}=${target.value}`);
  on('scroll', ({ target }) => `place of ${name(target)}=${Math.round(target.scrollLeft)},${Math.round(target.scrollTop)}`);
}
