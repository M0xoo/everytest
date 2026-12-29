// Where in the project a line of a script comes from.
import { readFileSync } from 'node:fs';
import { SourceMap } from 'node:module';

const maps = new WeakMap();
const mapOf = (module) => {
  if (!module.map) return null;
  if (!maps.has(module)) maps.set(module, new SourceMap(typeof module.map === 'string' ? JSON.parse(module.map) : module.map));
  return maps.get(module);
};

/** `scripts`: for each address of a script the modules in it, as the bundler listed them. */
export const placeOf = (stack, scripts) => {
  for (const [, name, line, column] of String(stack ?? '').matchAll(/\/__everytest\/([\w.-]+):(\d+):(\d+)/g)) {
    const modules = scripts.get(name);
    const module = modules?.findLast((one) => one.line <= Number(line));
    if (!module || module.file.includes('/node_modules/')) continue;
    const at = [Number(line) - module.line, Number(column) - 1];
    const entry = mapOf(module)?.findEntry(...at);
    if (entry && entry.originalLine === undefined) continue;
    return { file: module.file, line: (entry ? entry.originalLine : at[0]) + 1, column: (entry ? entry.originalColumn : at[1]) + 1 };
  }
  return null;
};

/** The lines around a place, as they are shown under a failure. */
export const snippetAt = ({ file, line, column }) => {
  try {
    const lines = readFileSync(file, 'utf8').split('\n');
    const first = Math.max(0, line - 3);
    const width = String(line + 2).length;
    return lines.slice(first, line + 2).flatMap((text, index) => {
      const number = first + index + 1;
      const row = `${number === line ? '>' : ' '} ${String(number).padStart(width)} | ${text}`;
      return number === line ? [row, `  ${' '.repeat(width)} | ${' '.repeat(column - 1)}^`] : [row];
    }).join('\n');
  } catch {
    return null;
  }
};
