// Runs in the page before anything else there, and tells what the page gets: the effect of commands, seen by neither tool.
(() => {
  document.currentScript.remove();
  const send = navigator.sendBeacon.bind(navigator);
  const id = Math.random().toString(36).slice(2);
  const at = location.pathname + location.search;
  // Names that are made up anew in every run are no difference.
  const plain = (text) => text.replace(/_r_\w+?_/g, '_r_#_').replace(/\d+/g, '#').slice(0, 60);
  const nameOf = (target) => (target.localName ? `${target.localName}${target.id ? `#${plain(target.id)}` : ''}${target.type ? `:${target.type}` : ''}` : target === document ? 'document' : 'window');
  let count = 0;
  const say = (...what) => send('http://localhost:3002/event', JSON.stringify({ id, at, count: count++, what }));
  say('opened');
  for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'contextmenu', 'keydown', 'keyup', 'input', 'change', 'submit', 'focusin', 'focusout']) {
    window.addEventListener(type, ({ target, key, button, detail }) => say(type, nameOf(target), key ?? button ?? '', /^(input|change)$/.test(type) ? plain(String(target.type === 'checkbox' ? target.checked : target.value ?? '')) : (detail ?? '')), true);
  }
})();
