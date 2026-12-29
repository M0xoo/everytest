// Marks the waits that tests ask for themselves, `waitForTimeout` and `setTimeout`, so that they are nobody's time but the
// test's. Each prints when it began and ended, and every tool's report has what a test printed; split.mjs reads it there.
// usage: node waits.mjs <folder with the tests and what they import> [files to leave alone, such as a server]
// changes the files: only in a copy of a project
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';

const [folder, ...others] = process.argv.slice(2);
const HELPER = 'own-waits';
const CALL = '.waitForTimeout(';

/** Where the bracket closes that opens before `at`. */
function closing(text, at) {
  for (let depth = 1, quote = ''; at < text.length; at++) {
    const letter = text[at];
    if (quote) {
      if (letter === '\\') at++;
      else if (letter === quote) quote = '';
    } else if ('\'"`'.includes(letter)) quote = letter;
    else if (letter === '(') depth++;
    else if (letter === ')' && --depth === 0) return at;
  }
}

function marked(text) {
  for (let at = text.indexOf(CALL); at >= 0; at = text.indexOf(CALL, at + 1)) {
    const end = closing(text, at + CALL.length);
    if (end) text = `${text.slice(0, end + 1)}.then(waited())${text.slice(end + 1)}`;
  }
  return text;
}

writeFileSync(
  join(folder, `${HELPER}.ts`),
  `const told = (from) => console.log(\`[own wait] \${from} \${Date.now()}\`);
export const waited = () => {
  const from = Date.now();
  return () => told(from);
};
const later = (run, ms, ...given) => {
  const from = Date.now();
  return setTimeout(() => {
    told(from);
    run(...given);
  }, ms);
};
export { later as setTimeout };
`,
);
for (const entry of readdirSync(folder, { recursive: true, withFileTypes: true })) {
  const file = join(entry.parentPath, entry.name);
  if (!/\.[mc]?[jt]sx?$/.test(entry.name) || file.includes('node_modules') || entry.name === `${HELPER}.ts`) continue;
  if (others.includes(relative(folder, file))) continue;
  const text = readFileSync(file, 'utf8');
  const names = [text.includes(CALL) && 'waited', /(?<![.\w])setTimeout\(/.test(text) && 'setTimeout'].filter(Boolean);
  if (!names.length) continue;
  if (!/^(im|ex)port\b/m.test(text)) {
    console.log(`NOT marked, it is no module: ${file}`);
    continue;
  }
  const from = relative(dirname(file), join(folder, `${HELPER}.js`));
  // On the first line, as tests are known by their line.
  writeFileSync(file, `import { ${names.join(', ')} } from '${from.startsWith('.') ? from : `./${from}`}'; ${marked(text)}`);
  console.log(`marked: ${file}`);
}
