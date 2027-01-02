// Puts variables into a file: `fill.mjs <from> <to>`. One that is missing or empty is an error.
import { readFileSync, writeFileSync } from 'node:fs';

const [from, to] = process.argv.slice(2);
const filled = readFileSync(from, 'utf8').replace(/\$\{(\w+)\}/g, (_, name) => {
  if (!process.env[name]) throw new Error(`${name} is not set`);
  return process.env[name];
});
writeFileSync(to, filled);
