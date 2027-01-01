// Runs this suite with Cypress and keeps how every test ended and what it saw, for the comparison.
// usage: node run.mjs <output> [spec]   (with Cypress installed here; PART as for compare.mjs)
import { existsSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { PROJECTS } from './components.mjs';
import { lines } from './options/lines.mjs';
import { serve } from './server.mjs';
import versions from './version.js';
import { begin, forget, seenIn } from './witness.mjs';

const cypress = createRequire(import.meta.url)('cypress');
const [output, spec = 'cypress/e2e/*.cy.*'] = process.argv.slice(2);
const facts = `${output}.facts`;
rmSync(facts, { force: true });
process.env.FACTS = facts;
process.env.EFFECTS = `${output}.effects`;
begin(process.env.EFFECTS);
process.env.CYPRESS_FROM_SHELL = 'shell';
const close = await serve([4600, 4601]);
const browser = process.env.BROWSER || 'chrome';
const tests = {};
const seen = [];
const failures = [];
/** Several runs may have the same test, so `line` says which one it was. */
const run = async (options, line = '') => {
  rmSync(facts, { force: true });
  const { runs = [], message } = await cypress.run({ browser, quiet: true, ...options });
  if (message) failures.push(`${line}${message}`);
  for (const { spec, tests: ended, error } of runs) {
    if (error) tests[`${line}${spec.name}`] = { state: 'broken', attempts: [], error };
    for (const test of ended) {
      const name = `${line}${[spec.name, ...test.title].join(' › ')}`;
      tests[name] = { state: test.state, attempts: test.attempts.map(({ state }) => state), error: test.displayError ?? null };
    }
  }
  if (!existsSync(facts)) return;
  for (const told of readFileSync(facts, 'utf8').trim().split('\n')) {
    const { title, ...more } = JSON.parse(told);
    seen.push({ title: `${line}${title}`, ...more });
  }
};
if (process.env.PART !== 'components') {
  await run({ spec });
  await run({ project: 'files' });
}
if (process.env.PART !== 'tests') for (const { name, folder, config } of PROJECTS) await run({ project: folder, configFile: config, testingType: 'component' }, `${name}: `);
// Cypress looks for reporters nowhere else.
if (!existsSync('options/node_modules')) symlinkSync(resolve('node_modules'), 'options/node_modules', 'junction');
forget();
if (process.env.PART !== 'components') for (const [index, words] of lines(versions.version).entries()) await run(await cypress.cli.parseRunArguments(['cypress', 'run', ...words]), `line ${index + 1}, `);
close();
writeFileSync(output, JSON.stringify({ version: versions.version, failure: failures.join('\n') || undefined, tests, seen, effects: seenIn(process.env.EFFECTS) }, null, 1));
const states = Object.values(tests).map(({ state }) => state);
console.log(versions.version, failures.join('\n'), Object.fromEntries([...new Set(states)].map((state) => [state, states.filter((one) => one === state).length])));
