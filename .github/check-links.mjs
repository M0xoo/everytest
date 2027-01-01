// Finds links and pictures in our Markdown that lead nowhere. It stays offline: other sites are not asked.
// With --site it also opens the links to everytest.dev, and wants our own page there: a placeholder answers 200 too.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
// A page whose feature is off is not on the site, and may link to pages that come with the feature.
const features = JSON.parse(readFileSync(join(root, 'site/src/features.json'), 'utf8'));
const isShown = (file) => !file.startsWith('site/docs/') || features[readFileSync(join(root, file), 'utf8').match(/^feature: (.+)$/m)?.[1]] !== false;
const files = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '*.md'], { cwd: root, encoding: 'utf8' })
  .trim().split('\n').filter((file) => existsSync(join(root, file)) && isShown(file));
const plugins = JSON.parse(readFileSync(join(root, 'site/plugins/catalog.json'), 'utf8')).plugins.map(({ id }) => id);
const OURS = 'https://github.com/M0xoo/everytest/blob/main/';
const SITE = /^https:\/\/everytest\.dev(\/|$)/;
const online = process.argv.includes('--site');

const withoutCode = (text) => text.replace(/^```[\s\S]*?^```/gm, '').replace(/`[^`\n]*`/g, 'code');
const slug = (title) => title.toLowerCase().replace(/[^\w\s-]/g, '').trim().replace(/\s/g, '-');
const headings = (file) => [...readFileSync(file, 'utf8').replace(/^```[\s\S]*?^```/gm, '').matchAll(/^#+ (.+)$/gm)].map(([, title]) => slug(title));

/** The file a link means, `null` when it is not ours to check. */
function target(from, path) {
  if (path.startsWith(OURS)) return join(root, path.slice(OURS.length));
  if (/^[a-z]+:/i.test(path)) return null;
  if (!path.startsWith('/')) return path ? join(root, dirname(from), path) : join(root, from);
  // Pages of the site link to each other by address.
  const [, kind, name] = path.match(/^\/(docs|plugins)\/([\w-]*)\/?$/) ?? [];
  if (kind === 'docs') return join(root, 'site/docs', `${name || 'getting-started'}.md`);
  if (kind === 'plugins' && (!name || plugins.includes(name))) return null;
  return join(root, 'site', path);
}

/** What is wrong with a page of our site, `null` when it is ours: each has the name in its title. */
async function siteProblem(address) {
  try {
    const answer = await fetch(address, { signal: AbortSignal.timeout(20_000) });
    if (!answer.ok) return `answers ${answer.status}`;
    const title = (await answer.text()).match(/<title>([^<]*)/)?.[1].trim() ?? '';
    return title.includes('EveryTest') ? null : `not our page, its title is "${title}"`;
  } catch (error) {
    return `no answer (${error.cause?.code ?? error.message})`;
  }
}

let broken = 0;
for (const file of files) {
  const text = withoutCode(readFileSync(join(root, file), 'utf8'));
  const links = [...text.matchAll(/\]\(([^)\s]+)\)/g), ...text.matchAll(/\b(?:src|srcset|href)="([^"]+)"/g)];
  for (const [, link] of links) {
    const [path, anchor] = link.split('#');
    const found = target(file, path);
    if (!found && !(online && SITE.test(path))) continue;
    const problem = !found ? await siteProblem(path) : !existsSync(found) ? 'no such file' : anchor && found.endsWith('.md') && !headings(found).includes(anchor) ? 'no such heading' : null;
    if (problem) {
      broken += 1;
      console.log(`${file}: ${link}: ${problem}`);
    }
  }
}
console.log(`${files.length} files, ${broken} broken links`);
process.exitCode = broken ? 1 : 0;
