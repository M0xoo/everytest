// What the page got, as it tells the server itself (../../witness.mjs), whatever ran the test.
export const watch = (test) => {
  const root = document.querySelector('[data-cy-root]');
  let count = 0;
  const say = (...what) => navigator.sendBeacon(`http://localhost:4600/seen?for=${test}`, JSON.stringify({ page: 1, count: count++, what }));
  say('watched', root.innerHTML);
  new MutationObserver(() => say('shows', root.innerHTML.replace(/data-v-\w+/g, 'data-v'), getComputedStyle(root.querySelector('output') ?? root).color)).observe(root, { childList: true, subtree: true, characterData: true });
};
