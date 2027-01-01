// How long the app itself works in a suite, in runs of their own, as recording takes time too.
// usage: node bench/suites/cypress-same/app.mjs <suite> <everytest binary> [rounds]   (in a checkout of the speed board)
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { median } from '../../board.mjs';
import { prepare } from '../../prepare.mjs';

const [name, binary, rounds = '3'] = process.argv.slice(2);
const own = import.meta.dirname;

// The server of the suite serves the app with the recorder, and a page whose delays are known.
const server = join(own, '../web/server.mjs');
const KNOWN = `
  if (pathname === '/worked') {
    let parts = '';
    for await (const part of request) parts += part;
    appendFileSync(join(process.env.EFFECTS, 'worked'), JSON.stringify([searchParams.get('page'), searchParams.get('about'), JSON.parse(parts)]) + '\\n');
    return response.writeHead(204).end();
  }
  if (pathname === '/known') {
    await new Promise((done) => setTimeout(done, Number(searchParams.get('server') ?? 0)));
    const work = { timer: "setTimeout(() => { out.textContent = 'done'; }, 300)", busy: "const end = performance.now() + 150; while (performance.now() < end); out.textContent = 'done'" }[searchParams.get('work')] ?? "out.textContent = 'done'";
    return response.writeHead(200, { 'content-type': 'text/html' }).end('<!doctype html><title>Known</title><script>' + RECORDER + '</script><button id="go">Go</button><p id="out"></p><script>go.onclick = () => { ' + work + ' }</script>');
  }
`;
const changed = [
  ['`</title>${TELL}`', '`</title><script>${RECORDER}</script>${TELL}`'],
  ["  if (pathname === '/empty')", `${KNOWN}  if (pathname === '/empty')`],
  ['const files = new Map();', `const RECORDER = ${JSON.stringify(readFileSync(join(own, 'recorder.js'), 'utf8'))};\nconst files = new Map();`],
].reduce((text, [old, now]) => {
  if (text.split(old).length !== 2) throw new Error(`the server has not ${old} once`);
  return text.replace(old, () => now);
}, readFileSync(server, 'utf8'));
writeFileSync(server, changed);

const { tools, run, suite, end } = await prepare(name, (all) => {
  all.find((tool) => tool.name === 'EveryTest').binary = realpathSync(binary);
  return all;
});
const CASES = { plain: '/known', 'server, 200 ms': '/known?server=200', 'timer, 300 ms': '/known?work=timer', 'busy, 150 ms': '/known?work=busy' };
for (const { at } of tools) {
  const tests = Object.entries(CASES).map(([title, path]) => `it('known: ${title}', () => { cy.visit('${path}'); cy.get('#go').click(); cy.get('#out').should('have.text', 'done'); });`);
  writeFileSync(join(at, 'cypress/e2e/known.cy.js'), `${tests.join('\n')}\n`);
}

const took = (parts) => parts.reduce((sum, [from, to], index) => sum + Math.max(0, Math.min(to, parts[index + 1]?.[0] ?? Infinity) - from), 0);
let last;
suite.look = (effects) => {
  const pages = new Map(readFileSync(join(effects, 'worked'), 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line)).map(([id, about, parts]) => [id, { about, took: took(parts) }]));
  last = [...pages.values()];
};
const seen = Object.fromEntries(tools.map((tool) => [tool.name, []]));
for (let round = 0; round <= Number(rounds); round++) {
  for (const tool of round % 2 ? tools : tools.toReversed()) {
    const { code, said } = await run(tool, { atOnce: 1, warm: false });
    if (code !== 0) throw new Error(`${tool.name}: exit code ${code}\n${said().slice(-6000)}`);
    if (round) seen[tool.name].push(last);
  }
}
end();

const sum = (pages) => pages.reduce((all, { took: one }) => all + one, 0);
const app = {};
for (const [tool, all] of Object.entries(seen)) {
  const own = all.map((pages) => pages.filter(({ about }) => !about.startsWith('/known')));
  app[tool] = median(own.map(sum)) / 1000;
  console.log(`${tool}: the app works ${app[tool].toFixed(2)} s in ${own[0].length} pages (rounds: ${own.map((pages) => (sum(pages) / 1000).toFixed(2)).join(', ')})`);
  const known = Object.fromEntries(Object.entries(CASES).map(([title, path]) => [title, median(all.map((pages) => sum(pages.filter(({ about }) => about === path))))]));
  for (const [title, ms] of Object.entries(known)) console.log(`  known ${title}: ${ms.toFixed(1)} ms${title === 'plain' ? '' : `, ${(ms - known.plain).toFixed(1)} more than plain`}`);
}
const lowest = Math.min(...Object.values(app));
console.log(`taken off both totals: ${lowest.toFixed(2)} s`);
writeFileSync(join('results', `${name}-app.json`), JSON.stringify({ app: lowest, tools: app, seen }));
