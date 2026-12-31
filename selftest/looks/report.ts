// The HTML report with runs made up to be hard to draw: its page is a file, and a run is put into it as `everytest check` does.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Page } from 'everytest';
import { WORDS } from './words';

const PAGE = readFileSync(join(__dirname, '../../plugins/html/src/page.html'), 'utf8');
const texts = Object.values(WORDS);
const SCREEN = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="1024"><rect width="1440" height="1024" fill="#f3f0e8"/></svg>')}`;

const step = (title: string, more: object = {}) => ({ title, start: 0, duration: 5_025_000, steps: [], ...more });
const tried = (text: string, status: string, attachments: object[] = []) => ({
  status, duration: 5_025_000, attachments, output: `${text}\n${text}`,
  errors: status === 'failed' ? [{ message: `Error: page.goto: net::ERR_CONNECTION_REFUSED at http://localhost:3000/${text}`, snippet: `  13 | \n> 14 | await page.getByText('${text}').click();` }] : [],
  steps: [step(`page.getByLabel('${text}').fill('${text}')`, { steps: [step(text)] }), step(`page.getByText('${text}').click()`, status === 'failed' ? { error: text } : {}), step(text, { unfinished: true })],
  views: [{ title: `The page then: http://localhost:3000/${text}`, lines: [`button "${text}"`] }],
});
const picture = (name: string, path = SCREEN) => ({ name, contentType: 'image/svg+xml', path, file: `${name}.svg`, start: null });
const file = (name: string) => ({ name, contentType: 'application/zip', path: 'data/trace.zip', file: 'trace.zip', start: null });

const one = (id: string, text: string, verdict: string, runs = [tried(text, verdict === 'passed' ? 'passed' : 'failed')]) =>
  ({ id, file: `tests/${text.replaceAll(' ', '-')}.spec.ts`, line: 14, titles: [text, text], project: text, verdict, notes: [`issue: https://example.com/${text}`], runs });
const TESTS = texts.flatMap((text, at) => [
  one(`failed-${at}`, text, 'failed', [tried(text, 'failed', [picture('screenshot'), picture(text), file(text)])]),
  one(`missing-${at}`, text, 'flaky', [tried(text, 'failed', [picture('screenshot', 'data/gone.png')]), tried(text, 'passed')]),
  one(`set_aside-${at}`, text, 'set_aside'),
  one(`passed-${at}`, text, 'passed'),
  one(`skipped-${at}`, text, 'skipped', []),
]);

const RUNS: Record<string, { tests: object[]; at?: string }> = {
  'no test': { tests: [] },
  'one test': { tests: [one('one', 'pays', 'passed')], at: 'one' },
  '1000 tests': { tests: Array.from({ length: 1000 }, (_, at) => one(`t${at}`, `adds mug ${at}`, at % 40 ? 'passed' : 'failed')) },
  'the list': { tests: TESTS, at: '' },
  ...Object.fromEntries(texts.flatMap((_, at) => ['failed', 'missing', 'set_aside', 'skipped'].map(verdict => [`${verdict}, ${Object.keys(WORDS)[at]}`, { tests: TESTS, at: `${verdict}-${at}` }]))),
};
export const STATES = Object.keys(RUNS);

/** Opens the report in one of its states, with all that can be unfolded. */
export async function open(page: Page, name: string) {
  const { tests, at } = RUNS[name];
  const run = JSON.stringify({ title: name === 'one test' ? null : WORDS.long, started: Date.now(), duration: 5_025_000, tests }).replaceAll('<', '\\u003c');
  await page.unrouteAll();
  await page.route('http://report.test/**', route => (new URL(route.request().url()).pathname === '/' ? route.fulfill({ body: PAGE.replace('/*RUN*/', () => run), contentType: 'text/html' }) : route.fulfill({ status: 404 })));
  await page.goto('about:blank');
  await page.goto(`http://report.test/${at === undefined ? '' : `#${at}`}`);
  await page.locator('header').waitFor();
  await page.evaluate(() => document.querySelectorAll('details').forEach(one => { one.open = true; }));
}
