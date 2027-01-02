// Copies the tests of a file whose titles match into a file of its own that also tells what the page does, and when.
import { readFileSync, writeFileSync } from 'node:fs';

const [from, to, titles] = process.argv.slice(2);
function watch() {
  const say = (...what) => console.log(`PROBE ${performance.now().toFixed(0)} ${what.join(' ')}`);
  const ids = new WeakMap();
  let count = 0;
  const id = (node) => ids.get(node) ?? ids.set(node, ++count).get(node);
  const name = (node) => {
    const at = node?.closest?.('[data-testid],button,input,[role]');
    return at ? `${at.dataset.testid ?? at.getAttribute('role') ?? at.nodeName}#${id(at)}${at.isConnected ? '' : ' (gone)'}` : String(node?.nodeName);
  };
  const watched = '[data-testid="field-form-fontSize"],[data-testid="field-form-groupId"]';
  addEventListener('DOMContentLoaded', () => {
    say('DOMContentLoaded', location.pathname.slice(0, 40));
    new MutationObserver((changes) => {
      for (const { type, target, oldValue, addedNodes, removedNodes } of changes) {
        if (type === 'attributes') {
          for (const mark of ['gap-active', 'ring-primary']) {
            const is = target.classList.contains(mark);
            if (is !== (oldValue ?? '').split(' ').includes(mark)) say(mark, is ? 'on' : 'off', name(target), `y ${target.getBoundingClientRect().y.toFixed(0)}`);
          }
          continue;
        }
        for (const [what, nodes] of [['removed', removedNodes], ['added', addedNodes]]) {
          for (const node of nodes) if (node.nodeType === 1) for (const one of [...(node.matches(watched) ? [node] : []), ...node.querySelectorAll(watched)]) say(what, name(one), `value ${one.value}`);
        }
      }
    }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['class'], attributeOldValue: true });
  });
  for (const type of ['mousedown', 'mouseup', 'click', 'pointercancel', 'keydown', 'input', 'change', 'focusin', 'focusout']) {
    addEventListener(type, (event) => {
      const { target } = event;
      const more = [event.isTrusted ? '' : '(script)', event.key ?? '', 'clientY' in event ? `at ${event.clientX.toFixed(0)},${event.clientY.toFixed(0)}` : '', target?.value !== undefined ? `value ${target.value}` : ''];
      say(type, name(target), ...more);
      if (type === 'input') for (const wait of [0, 20, 100]) setTimeout(() => say(`  ${wait} ms after input`, name(target), `value ${target.value}`), wait);
    }, true);
  }
  new PerformanceObserver((list) => list.getEntries().forEach((entry) => {
    if (/trpc/.test(entry.name)) say('answer', new URL(entry.name).pathname.slice(0, 70), `${entry.startTime.toFixed(0)}-${entry.responseEnd.toFixed(0)}`);
  })).observe({ type: 'resource', buffered: true });
}
const match = new RegExp(titles);
let found = 0;
const text = readFileSync(from, 'utf8').replace(/^(\s*)test\('([^']+)', async \(\{ page \}\) => \{$/gm, (all, _, title) => {
  if (!match.test(title)) return all;
  found++;
  return `${all}
    fs.appendFileSync(probed, '--- ${title}\\n');
    page.on('console', (message) => { if (message.text().startsWith('PROBE ')) fs.appendFileSync(probed, message.text() + '\\n'); });
    await page.addInitScript({ content: ${JSON.stringify(`(${watch})()`)} });`;
});
if (!found) throw new Error('no such test');
writeFileSync(to, `import fs from 'node:fs';\nconst probed = \`/tmp/probe-\${process.env.PROBE_TOOL}.txt\`;\n${text}
test.afterEach(async ({}, info) => { fs.appendFileSync(probed, \`--- ended \${info.status}\\n\`); });
`);
