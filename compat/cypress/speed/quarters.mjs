// Starts a command of Cypress four times at once, each with a quarter of the test files.
import { spawn } from 'node:child_process';
import { globSync } from 'node:fs';

const [command, ...given] = process.argv.slice(2);
const files = globSync('cypress/e2e/*.cy.js').sort();
const runs = [0, 1, 2, 3].map((quarter) => {
  const own = files.filter((_, index) => index % 4 === quarter);
  if (!own.length) return 0;
  return new Promise((done) => spawn(command, [...given, '--spec', own.join(',')], { stdio: 'inherit' }).on('exit', (code) => done(code ?? 1)));
});
process.exitCode = Math.max(...(await Promise.all(runs)));
