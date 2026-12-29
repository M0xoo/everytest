// Runs in the app before its own scripts and writes down when the app works: from a navigation or an input to the last thing the app
// then does, until the next beginning. The same rule as in compat/time, told by the app, as Cypress's inputs never leave the page.
(() => {
  document.currentScript.remove();
  const now = performance.now.bind(performance);
  const later = window.setTimeout.bind(window);
  const send = navigator.sendBeacon.bind(navigator);
  const id = Math.random().toString(36).slice(2);
  const about = location.pathname + location.search;
  const parts = [[0, now()]];
  let isTelling = false;
  const goOn = (part) => {
    part[1] = now();
    if (isTelling) return;
    isTelling = true;
    later(() => {
      isTelling = false;
      send(`/worked?page=${id}&about=${encodeURIComponent(about)}`, JSON.stringify(parts));
    }, 0);
  };
  for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'keydown', 'keypress', 'textInput', 'input', 'keyup', 'change', 'focus', 'blur']) {
    window.addEventListener(type, () => parts.push([now(), now()]), true);
    window.addEventListener(type, () => goOn(parts.at(-1)));
  }
  new MutationObserver(() => goOn(parts.at(-1))).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  window.addEventListener('load', () => goOn(parts[0]));
})();
