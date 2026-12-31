// Runs this suite with Cypress and keeps how every test ended and what it saw, for the comparison.
// usage: node run.mjs <output> [spec]   (with Cypress installed here)
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { serve } from './server.mjs';
import { begin, seenIn } from './witness.mjs';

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
const result = await cypress.run({ browser, spec, quiet: true });
const files = await cypress.run({ browser, project: 'files', quiet: true });
close();
const tests = {};
for (const run of [...(result.runs ?? []), ...(files.runs ?? [])]) {
  if (run.error) tests[run.spec.name] = { state: 'broken', attempts: [], error: run.error };
  for (const test of run.tests) {
    const name = [run.spec.name, ...test.title].join(' › ');
    tests[name] = { state: test.state, attempts: test.attempts.map(({ state }) => state), error: test.displayError ?? null };
  }
}
const seen = readFileSync(facts, 'utf8').trim().split('\n').map((line) => JSON.parse(line));
writeFileSync(output, JSON.stringify({ version: result.cypressVersion, failure: result.message ?? files.message, tests, seen, effects: seenIn(process.env.EFFECTS) }, null, 1));
const states = Object.values(tests).map(({ state }) => state);
console.log(result.cypressVersion, result.message ?? files.message ?? '', Object.fromEntries([...new Set(states)].map((state) => [state, states.filter((one) => one === state).length])));
