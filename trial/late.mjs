// Copies one test of a project into a file of its own that also tells when the page takes over what a script gave it, and when that is read.
import { readFileSync, writeFileSync } from 'node:fs';

const [from, to, title] = process.argv.slice(2);
function watch() {
  const say = (...what) => console.log(`PROBE ${(performance.timeOrigin + performance.now()).toFixed(1)} ${what.join(' ')}`);
  window.sayProbe = say;
  const value = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
  Object.defineProperty(HTMLInputElement.prototype, 'value', {
    ...value,
    set(given) {
      const inputs = [...document.querySelectorAll('input')];
      const before = value.get.call(this);
      value.set.call(this, given);
      if (before !== given) say('input', inputs.indexOf(this), 'gets', given, 'from', new Error().stack.split('\n').slice(-3).map((line) => line.trim().replace(/https?:\S*\//, '')).join(' < '));
    },
  });
  const frame = () => requestAnimationFrame(() => { if (window.probing > 0) { window.probing--; say('picture'); } frame(); });
  frame();
}
let text = readFileSync(from, 'utf8');
const once = (a, b) => {
  if (!text.includes(a)) throw new Error(`not there: ${a}`);
  text = text.replace(a, b);
};
const begin = `test("${title}", async ({ page }) => {`;
once(begin, `${begin}
      fs.appendFileSync(probed, '--- another\\n');
      page.on('console', (message) => { if (message.text().startsWith('PROBE ')) fs.appendFileSync(probed, message.text() + '\\n'); });
      await page.evaluate(${JSON.stringify(`(${watch})()`)});`);
once('(window as any).survey.data = {', `(window as any).probing = 4; (window as any).sayProbe('script'); (window as any).survey.data = {`);
const read = 'expect(await commentInput.inputValue()).toBe("abc");';
const at = text.indexOf(begin);
text = text.slice(0, at) + text.slice(at).replace(read, `const asked = Date.now();
      const seen = await commentInput.inputValue();
      fs.appendFileSync(probed, \`PROBE \${Date.now()} READ asked \${asked} seen \${seen}\\n\`);
      expect(seen).toBe("abc");`);
if (!text.includes('READ asked')) throw new Error('no such read');
writeFileSync(to, `import fs from 'node:fs';\nconst probed = \`/tmp/probe-\${process.env.PROBE_TOOL}.txt\`;\n${text}`);
