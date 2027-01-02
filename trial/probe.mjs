// Copies one test of a project into a file of its own that also tells what the page does, when, around the click.
import { readFileSync, writeFileSync } from 'node:fs';

const [from, to, title] = process.argv.slice(2);
function watch() {
  const button = '[data-testid="document-table-action-btn"]';
  const told = [];
  const say = (...what) => { told.push(`${performance.now().toFixed(0)} ${what.join(' ')}`); console.log(`PROBE ${told.at(-1)}`); };
  const ids = new WeakMap();
  let count = 0;
  const id = (node) => ids.get(node) ?? ids.set(node, ++count).get(node);
  const alive = (node) => Object.keys(node).some((key) => key.startsWith('__reactProps'));
  addEventListener('load', () => say('load'));
  addEventListener('DOMContentLoaded', () => {
    say('DOMContentLoaded');
    const look = (node, what) => {
      if (node.nodeType !== 1) return;
      for (const [name, selector] of [['button', button], ['menu', '[role="menu"]'], ['h1', 'h1,h2']]) {
        const found = [...(node.matches(selector) ? [node] : []), ...node.querySelectorAll(selector)];
        if (found.length) say(what, name, found.map((one) => `${id(one)}${alive(one) ? '' : ' (no react)'}`).slice(0, 4).join(','), name === 'h1' ? found[0].textContent.slice(0, 20) : '');
      }
    };
    look(document.documentElement, 'there is');
    new MutationObserver((changes) => {
      for (const { type, target, attributeName, addedNodes, removedNodes } of changes) {
        if (type === 'attributes') { if (target.matches(`${button},[role="menu"]`)) say(attributeName, id(target), target.getAttribute(attributeName)); continue; }
        removedNodes.forEach((node) => look(node, 'removed'));
        addedNodes.forEach((node) => look(node, 'added'));
      }
    }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-state', 'aria-expanded'] });
  });
  for (const type of ['pointerdown', 'mousedown', 'pointerup', 'click', 'pointercancel', 'keydown', 'scroll', 'focusin', 'blur']) {
    addEventListener(type, (event) => {
      const at = event.target?.closest?.(button);
      const react = at && alive(at);
      setTimeout(() => say(type, at ? `button ${id(at)}${react ? '' : ' (no react)'}` : event.target?.nodeName, event.defaultPrevented ? 'prevented' : ''));
    }, true);
  }
  new PerformanceObserver((list) => list.getEntries().forEach((entry) => {
    if (/trpc|\.data|manifest/.test(entry.name)) say('answer', new URL(entry.name).pathname.slice(0, 70), `${entry.startTime.toFixed(0)}-${entry.responseEnd.toFixed(0)}`);
  })).observe({ type: 'resource', buffered: true });
  new PerformanceObserver((list) => list.getEntries().forEach((entry) => say('long task', entry.startTime.toFixed(0), entry.duration.toFixed(0)))).observe({ type: 'longtask', buffered: true });
}
const text = readFileSync(from, 'utf8');
const begin = `test('${title}', async ({ page }) => {`;
if (!text.includes(begin)) throw new Error('no such test');
const lines = `
    const file = \`/tmp/probe-\${process.env.PROBE_TOOL}.txt\`;
    fs.appendFileSync(file, '--- another\\n');
    page.on('console', (message) => { if (message.text().startsWith('PROBE ')) fs.appendFileSync(file, message.text() + '\\n'); });
    await page.addInitScript({ content: ${JSON.stringify(`(${watch})()`)} });
`;
writeFileSync(to, text.replace(begin, begin + lines));
