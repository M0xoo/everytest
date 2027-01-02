// The files of a folder, without those that its .gitignore files leave out, by the rules of Playwright.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';

/** Why a test file that was not sent makes the run fail. */
export const KEPT_BACK = 'Git ignores this file, so it stayed on your computer and its tests cannot run here.\nSend it with `git add -f`, or copy it to the machine once';

/** Every file below a directory, in the order Playwright runs them. Rules come from the folders above it; `status` is 'taken', or 'searched' if only a rule with ! can take what is below. */
export function* walk(directory, leavesOutIgnored, rules = [], status = 'taken') {
  if (leavesOutIgnored) rules = [...rules, ...rulesIn(directory)];
  for (const entry of readdirSync(directory, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    if (entry.name === 'node_modules' || entry.name === '.everytest' || entry.name.startsWith('.git')) continue;
    const path = join(directory, entry.name);
    const its = rules.reduce((before, rule) => apply(rule, before, path, entry.isDirectory()), status);
    if (entry.isDirectory()) {
      if (its !== 'ignored') yield* walk(path, leavesOutIgnored, rules, its);
    } else if (its === 'taken') yield path;
  }
}

/** Whether `walk` would come to this path if there was a file. */
export function wouldTake(directory, leavesOutIgnored, path) {
  const names = relative(directory, path).split(sep);
  if (names[0] === '..' || isAbsolute(names[0])) return false;
  let rules = [];
  let status = 'taken';
  let at = directory;
  for (const [index, name] of names.entries()) {
    if (leavesOutIgnored) rules = [...rules, ...rulesIn(at)];
    at = join(at, name);
    status = rules.reduce((before, rule) => apply(rule, before, at, index < names.length - 1), status);
    if (status === 'ignored') return false;
  }
  return status === 'taken';
}

function rulesIn(directory) {
  const own = join(directory, '.gitignore');
  if (!existsSync(own)) return [];
  const lines = readFileSync(own, 'utf8').split(/\r?\n/).map((line) => line.trim());
  return lines.filter((line) => line && !line.startsWith('#')).map((line) => rule(line, directory));
}

function rule(line, folder) {
  const pattern = line.replace(/^!+/, '');
  const parts = pattern.split('/').map((part) => (part === '**' || part === '' ? part : nameRegex(part)));
  return { folder, parts, keeps: (line.length - pattern.length) % 2 === 1 };
}

function apply(rule, status, path, isFolder) {
  if ((status === 'taken') === rule.keeps) return status;
  const names = relative(rule.folder, path).split(sep);
  const fits = (end, mayGoOn) => isAbout(rule, ['', ...names, ...end], mayGoOn) || isAbout(rule, [...names, ...end], mayGoOn);
  if (fits([], false) || (isFolder && fits([''], false))) return rule.keeps ? 'taken' : 'ignored';
  return isFolder && rule.keeps && fits([], true) ? 'searched' : status;
}

/** Without a slash a rule is about a name in any folder. */
function isAbout({ parts }, path, mayGoOn) {
  return fitsParts(parts, parts.length === 1 ? [path.findLast((name) => name)] : path, mayGoOn);
}

/** Whether the parts of a rule are those of a path, or go on from there. */
function fitsParts([part, ...rest], path, mayGoOn) {
  if (part === undefined) return path.length === 0 || (path.length === 1 && path[0] === '');
  if (!path.length) return mayGoOn;
  if (part === '**') return !rest.length || mayGoOn || path.some((_, skipped) => fitsParts(rest, path.slice(skipped), false));
  const [name, ...below] = path;
  return (part === '' ? name === '' : name !== '' && part.test(name)) && fitsParts(rest, below, mayGoOn);
}

/** A name with *, ? and […]. */
function nameRegex(name) {
  const source = name.replace(/\\(.)|\*|\?|\[([!^]?)([^\]]*)\]|[.+^$(){}|[\]\\/]/g, (token, literal, sign, choices) => {
    if (literal !== undefined) return literal.replace(/\W/, '\\$&');
    if (token === '*') return '.*';
    if (token === '?') return '.';
    if (choices !== undefined) return `[${sign && '^'}${choices.replaceAll('\\', '\\\\')}]`;
    return `\\${token}`;
  });
  return new RegExp(`^${source}$`);
}
