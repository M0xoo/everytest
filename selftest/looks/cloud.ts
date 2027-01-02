// The pages of the server without the server: its files, and answers made up to be hard to draw.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, type Page } from 'everytest';
import { WORDS } from './words';

const WEB = join(__dirname, '../../crates/server/web');
const HOST = 'http://cloud.test';
const TYPES = { js: 'text/javascript', css: 'text/css', svg: 'image/svg+xml', woff2: 'font/woff2' };
const MINUTE = 60_000;
const now = Date.now();

const texts = Object.values(WORDS);

/** A test and how it ends: `lost` finds no button, `total` gets another text, `terminal` shows text, `error` has a long address, `unseen` has no screen. */
type Ends = 'passed' | 'skipped' | 'lost' | 'total' | 'terminal' | 'error' | 'unseen' | 'running';
interface Made { id: string; title: string; ends: Ends }

const errors = (text: string) => ({
  lost: { title: `page.getByRole('button', { name: '${text}' }).click()`, message: `locator.click: Timeout 5000ms exceeded.\nCall log:\n  - waiting for getByRole('button', { name: '${text}' })\n  no element matches` },
  total: { title: `expect(page.getByRole('status')).toHaveText('${text}')`, message: `expect(locator).toHaveText(expected) failed\n\nLocator: getByRole('status')\nExpected: "${text}"\nReceived: "${text} 9,007,199,254,740,991"` },
  error: { title: `page.goto('/${text}')`, message: `Error: page.goto: net::ERR_CONNECTION_REFUSED at http://localhost:3000/${text}/${text}?of=${text}` },
});

const UNSEEN = 'The screen was not drawn within 5 seconds after the test failed.';

function played({ id, title, ends }: Made, worker: number, at: number) {
  const began = { event: 'began', test: id, attempt: 0, carries_on: false, at, worker };
  const ended = (status: string, duration: number, said: string[] = []) => ({ event: 'ended', test: id, status, duration, kept: ends === 'lost', annotations: ends === 'unseen' ? [{ type: 'no picture', description: UNSEEN }] : [], errors: said.map(message => ({ message, file: 'checkout.spec.ts', line: 14 })), page_errors: ends === 'error' ? [`TypeError: ${title} is not a function`] : [] });
  if (ends === 'skipped') return [began, ended('skipped', 0)];
  const lines: object[] = [began];
  const does = (step: number, title: string, start: number, duration: number, shows?: object, error: string | null = null) => {
    lines.push({ event: 'step_began', test: id, step, parent: 0, title, kind: 'pw:api', start, file: 'checkout.spec.ts', line: 14 + step });
    if (shows) lines.push({ event: 'screen', test: id, at: start + duration / 2, shows });
    lines.push({ event: 'step_ended', test: id, step, duration, error, kept: false });
  };
  if (ends === 'terminal') does(1, `terminal.run('${title}')`, 0, 400, { text: `$ ${title}\n${title.repeat(3)}` });
  else does(1, "page.goto('/')", 0, 900, ends === 'unseen' ? undefined : { file: 'screen.svg' });
  does(2, `page.getByLabel('${title}').fill('${title}')`, 900, 100, ends === 'unseen' ? undefined : { file: ends === 'total' ? 'missing.svg' : 'screen.svg' });
  if (ends === 'running') return lines;
  const failed = errors(title)[ends === 'unseen' ? 'total' : ends as 'lost'];
  if (!failed) return [...lines, ended('passed', 1000)];
  does(3, failed.title, 1000, 1010, undefined, failed.message);
  if (ends === 'lost') lines.push({ event: 'seen', test: id, view: { name: 'page', title, url: `http://localhost:3000/${title}`, size: [1440, 1024], lines: [`button "${title}"`], areas: [[64, 560, 190, 80]], similar: [`button "${title}"`], similar_areas: [[64, 560, 190, 80]] } });
  return [...lines, ended('failed', 2010, [failed.message])];
}

function recorded(tests: Made[], isOver: boolean) {
  const free = [0, 0, 0, 0];
  const lines: object[] = [
    { event: 'run', version: 1, id: 'r', started: now, root: '/project' },
    { event: 'found', tests: tests.map(({ id, title }) => ({ id, project: '', file: `${title.replace(/\W+/g, '-')}.spec.ts`, line: 14, titles: ['shop', title], plugins: [] })) },
  ];
  for (const test of tests) {
    const worker = free.indexOf(Math.min(...free));
    const told = played(test, worker, free[worker]);
    lines.push(...told);
    free[worker] += ((told.at(-1) as { duration?: number }).duration ?? 1000) + 40;
  }
  if (isOver) lines.push({ event: 'finished', passed: false, duration: Math.max(...free), problem: null });
  return `${lines.map(line => JSON.stringify(line)).join('\n')}\n`;
}

const FAILS: Ends[] = ['lost', 'total', 'error', 'terminal'];
/** Tests that fail in every way with every text, and as many that pass. */
const TESTS = texts.flatMap((title, at) => [
  ...FAILS.map(ends => ({ id: `${ends}-${at}`, title, ends })),
  { id: `passed-${at}`, title, ends: 'passed' as Ends },
]);
const many = (count: number, ends: Ends = 'passed') => Array.from({ length: count }, (_, at) => ({ id: `t${at}`, title: `adds mug ${at}`, ends: at % 40 === 7 ? 'lost' as Ends : ends }));

const people = texts.map(name => ({ name: name.slice(0, 200), kind: 'person' }));
const run = (id: string, given: object = {}) => ({ id, number: 12_345, project: 'averyveryveryveryverylongprojectname-1', branch: WORDS.word, commit: 'a41c9e2', message: WORDS.long, by: people[0], account: 'acme', tests: 1_234_567, done: 1_234_567, failed: 0, state: 'passed', started: now - 9 * MINUTE, duration: 5_025_000, ...given });
const RECORDINGS: Record<string, { about: object; tests: Made[] }> = {
  failed: { about: { state: 'failed', failed: 12, tests: TESTS.length, done: TESTS.length, held: [{ test: 'lost-0', until: now + 15 * MINUTE }] }, tests: TESTS },
  unseen: { about: { state: 'failed', failed: 1, tests: 1, done: 1 }, tests: [{ id: 'one', title: WORDS.word, ends: 'unseen' }] },
  passed: { about: { tests: 1, done: 1 }, tests: [{ id: 'one', title: WORDS.word, ends: 'passed' }] },
  many: { about: { state: 'failed', tests: 1000, done: 1000, failed: 25 }, tests: many(1000) },
  running: { about: { state: 'running', tests: 40, done: 30, duration: undefined }, tests: [...many(36), ...many(4, 'running').map(test => ({ ...test, id: `now-${test.id}` }))] },
  stopped: { about: { state: 'stopped', tests: 40, done: 3 }, tests: many(3) },
  empty: { about: { tests: 0, done: 0 }, tests: [] },
  waiting: { about: { state: 'waiting', done: 0, duration: undefined }, tests: [] },
  refused: { about: { state: 'refused', done: 0, duration: undefined, why: `The 200 minutes of this month are used. ${WORDS.long} ${WORDS.word}` }, tests: [] },
};
const RUNS = Object.entries(RECORDINGS).map(([id, { about }], at) => run(id, { ...about, by: people[at % people.length], branch: texts[at % texts.length], message: texts[at % texts.length] }));

const fix = (title: string, ends: 'lost' | 'total' | 'error', given: object = {}) => ({
  project: 'averyveryveryveryverylongprojectname-1', branch: title, run: 'failed', test: 'lost-0', titles: ['shop', title], file: 'checkout.spec.ts', line: 14, since: now - 9 * MINUTE, tests: 1_234, step: 5,
  title: errors(title)[ends].title, error: errors(title)[ends].message, similar: ends === 'lost' ? [`link "${title}"`] : [], ...given,
});
const FIXES = texts.flatMap((title, at) => [
  fix(title, 'lost', { picture: at ? 'screen.svg' : 'missing.svg', again: { run: 'running', by: people[at], since: now - 2 * MINUTE } }),
  fix(title, 'total'),
  fix(title, 'error', { text: `$ ${title}\n${title.repeat(3)}` }),
]);

const members = (count: number) => Array.from({ length: count }, (_, at) => ({ id: `p${at}`, name: at < 6 ? texts[at] : `Person ${at}`, role: ['owner', 'member', 'viewer'][at % 3], since: now, keys: at === 1 ? texts.map(name => ({ name: name.slice(0, 60) })) : [] }));
const keys = (count: number) => Array.from({ length: count }, (_, at) => ({ id: `k${at}`, name: (texts[at] ?? `CI ${at}`).slice(0, 60), project: 'averyveryveryveryverylongprojectname-1', by: texts[at % 6].slice(0, 200), made: now, ends: now + 90 * 1440 * MINUTE, last: at % 2 ? now : undefined }));
const projects = (count: number) => Array.from({ length: count }, (_, at) => ({ id: `averyveryveryveryverylongprojectname-${at}`, tests: 1_234_567, failing: at, minutes: at % 2 ? 1_234_567 : undefined, keeps_files: at % 3 > 0 }));

const EVENTS = ['run.started', 'run.passed', 'run.failed', 'run.stopped', 'run.recovered', 'test.flaky'];
const BECAME = ['sent', 'waiting', 'failed'];

/** Fifty runs, and what each of so many tests did in them. */
const overTime = (count: number) => ({
  runs: Array.from({ length: 50 }, (_, at) => run(at ? `r${at}` : 'failed', { started: now - at * 400 * MINUTE })),
  tests: Array.from({ length: count }, (_, at) => ({
    test: `t${at}`, project: at % 2 ? 'Mobile Safari' : '', file: `${WORDS.word}.spec.ts`, line: 1234, titles: ['shop', texts[at] ?? `adds mug ${at}`],
    runs: Array.from({ length: 50 }, (_, of) => {
      const verdict = ['failed', 'flaky', 'aside', 'passed', 'skipped', 'not-run'][of < 20 && at % 6 < 3 ? at % 6 : (at * of) % 7 === 5 ? 1 : 3];
      return at === 1 && of < 9 ? null : { verdict, duration: of < 10 ? 5_025_000 : 1000, ...(!['passed', 'skipped'].includes(verdict) && { error: `Error: ${texts[at % texts.length]}` }) };
    }),
  })),
});

/** What the server says, at its worst. A state changes some of it. */
export const ANSWERS: Record<string, unknown> = {
  '/v1': { version: '0.0.0', signIn: [{ id: 'github', name: 'GitHub' }, { id: 'own', name: WORDS.word }, { id: 'google', name: WORDS.long }], minutes: { proven: 200, start: 50 } },
  '/v1/me': {
    id: 'p0', name: WORDS.word, canMakeTeam: true,
    accounts: [
      { id: 'mine', name: WORDS.word, own: true, role: 'owner', people: 1, used: 5, of: 200 },
      { id: 'acme', name: 'averyveryveryveryverylongnameofateam-1', role: 'owner', people: 1_234, used: 1_234_567, of: 200 },
      { id: 'look', name: 'averyveryveryveryverylongnameofateam-2', role: 'viewer', people: 2 },
    ],
  },
  fixes: { tests: 1_234_567, failing: 123_456, fixes: FIXES, projects: projects(12) },
  runs: { runs: RUNS, more: true },
  projects: projects(3),
  keys: keys(6),
  usage: { used: 1_234_567, of: 200, renews: now, stored: 1.2e15, limits: { minutes: 60, processors: 4, memory: 16, runs: 1000, days: 90 }, by: texts.map(name => ({ name, projects: { 'averyveryveryveryverylongprojectname-1': 1_234_567, 'tinmug-cli': 1 } })) },
  members: { members: members(6), invitations: texts.map((who, at) => ({ id: `i${at}`, who: who.slice(0, 200), how: at % 2 ? 'mail' : 'own', role: 'member', ends: now + MINUTE })) },
  tests: overTime(12),
  webhooks: texts.map((name, at) => ({ id: `w${at}`, url: `https://hooks.tinmug.example/${at ? encodeURIComponent(name) : WORDS.word}`, events: at % 2 ? ['run.failed'] : EVENTS, by: name, made: now, ...(at && { last: BECAME[at % 3] }) })),
  deliveries: { next: 'more', deliveries: texts.flatMap((branch, at) => BECAME.map((state, of) => ({
    id: `d${at}-${of}`, event: `e${at}`, type: EVENTS[(at + of) % EVENTS.length], run: 'failed', at: now - at * 400 * MINUTE, state, ...(state === 'waiting' && { next: now + 9 * MINUTE }),
    tries: [{ at: now - MINUTE, error: branch }, { at: now, status: state === 'sent' ? 204 : 500 }], ...(at !== 1 && { body: { id: `e${at}`, run: run('failed', { branch }) } }),
  }))) },
  invitation: { name: 'averyveryveryveryverylongnameofateam-3', by: WORDS.word, who: WORDS.word, how: 'own', role: 'member' },
};
const NOTHING = { fixes: { tests: 0, failing: 0, fixes: [], projects: [] }, runs: { runs: [], more: false }, projects: [], keys: [], tests: { runs: [], tests: [] }, webhooks: [], deliveries: { deliveries: [] }, members: { members: members(1), invitations: [] } };
const THOUSAND = { fixes: { tests: 1000, failing: 1000, fixes: Array.from({ length: 1000 }, (_, at) => fix(`adds mug ${at}`, 'lost')), projects: projects(1000) }, runs: { runs: Array.from({ length: 1000 }, (_, at) => run(`r${at}`, { started: now - at * 40 * MINUTE })), more: true }, projects: projects(1000), keys: keys(1000), tests: overTime(1000), members: { members: members(1000), invitations: [] } };

const press = (name: string | RegExp) => (page: Page) => page.getByRole('button', { name }).first().click();

/** What is shown only once, right after it is made. */
async function made(page: Page, name: string) {
  await page.locator('.fill').getByRole('button', { name }).click();
  await expect(page.locator('.made')).toBeVisible();
}

/** Every page and its states: where it is, what the server says there, and what has to be done to see it. */
const PAGES: Record<string, { path: string; says?: Record<string, unknown>; does?: (page: Page) => Promise<unknown> }> = {
  'sign in': { path: '/sign-in' },
  'sign in, after an error, for the command': { path: `/sign-in?port=1&challenge=2&error=${encodeURIComponent(`${WORDS.long} ${WORDS.word}`)}` },
  'sign in, no way': { path: '/sign-in', says: { '/v1': { version: '0', signIn: [] } } },
  'runs': { path: '/acme' },
  'runs, of one project': { path: '/acme?project=averyveryveryveryverylongprojectname-1' },
  'runs, one': { path: '/acme', says: { runs: { runs: RUNS.slice(0, 1), more: false }, projects: projects(1) } },
  'runs, 1000': { path: '/acme', says: THOUSAND },
  'runs, none': { path: '/acme', says: NOTHING },
  'runs, none, as a viewer': { path: '/look', says: NOTHING },
  'the menu': { path: '/acme', does: page => page.locator('summary').first().click() },
  'machines': { path: '/acme/machines' },
  'machines, nothing used': { path: '/acme/machines', says: { usage: { used: 0, by: [], stored: 0 } } },
  'keys': { path: '/acme/keys' },
  'keys, none': { path: '/acme/keys', says: NOTHING },
  'keys, 1000': { path: '/acme/keys', says: THOUSAND },
  'keys, as a viewer': { path: '/look/keys' },
  'keys, the question before one ends': { path: '/acme/keys', does: press(/^Withdraw/) },
  'keys, one just made': { path: '/acme/keys', does: async page => { await page.getByLabel('New key').fill('CI'); await made(page, 'Make the key'); } },
  'tests': { path: '/acme/tests' },
  'tests, none fails': { path: '/acme/tests', says: { tests: { ...overTime(0), tests: overTime(12).tests.filter((_, at) => at === 7) } } },
  'tests, no run is over': { path: '/acme/tests', says: { tests: NOTHING.tests } },
  'tests, no runs': { path: '/acme/tests', says: { ...NOTHING, projects: projects(1) } },
  'tests, no project': { path: '/acme/tests', says: NOTHING },
  'tests, 1000': { path: '/acme/tests', says: THOUSAND, does: press(/^Show all/) },
  'webhooks': { path: '/acme/webhooks' },
  'webhooks, none': { path: '/acme/webhooks', says: { webhooks: [] } },
  'webhooks, no project': { path: '/acme/webhooks', says: NOTHING },
  'webhooks, the question before one ends': { path: '/acme/webhooks', does: press(/^Remove/) },
  'webhooks, one just made': { path: '/acme/webhooks', does: async page => { await page.getByLabel('New webhook').fill('https://hooks.tinmug.example'); await made(page, 'Make the webhook'); } },
  'messages': { path: '/acme/webhooks?webhook=w0' },
  'messages, none': { path: '/acme/webhooks?webhook=w0', says: { deliveries: { deliveries: [] } } },
  'messages, all open': { path: '/acme/webhooks?webhook=w0', does: page => page.evaluate(() => { for (const one of document.querySelectorAll<HTMLDetailsElement>('.messages details')) one.open = true; }) },
  'people': { path: '/acme/people' },
  'people, one': { path: '/acme/people', says: NOTHING },
  'people, 1000': { path: '/acme/people', says: THOUSAND },
  'people, the question before one goes': { path: '/acme/people', does: press(/^Remove/) },
  'people, a link just made': { path: '/acme/people', does: async page => { await page.getByLabel('Who').fill('somebody'); await made(page, 'Make the link'); } },
  'an invitation': { path: '/join/other/secret' },
  'an invitation that is over': { path: '/join/other/secret', says: { invitation: undefined } },
  'an invitation to a team one is in': { path: '/join/acme/secret' },
  'a new team': { path: '/new-team' },
  'no such page': { path: '/nobody' },
  'a page that did not load': { path: '/acme', says: { '/v1/me': undefined } },
  ...Object.fromEntries(Object.keys(RECORDINGS).map(id => [`run, ${id}`, { path: `/runs/${id}` }])),
  ...Object.fromEntries(texts.flatMap((_, at) => FAILS.filter(ends => ends === 'lost' || at < 2).map(ends => [`replay, ${ends}, ${Object.keys(WORDS)[at]}`, { path: `/runs/failed?test=${ends}-${at}` }]))),
  'tests over time': { path: '/runs/failed?times' },
  'replay, no screen': { path: '/runs/unseen?test=one' },
  'replay, passed': { path: '/runs/passed?test=one' },
};

export const STATES = Object.keys(PAGES);

const SCREEN = '<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="1024"><rect width="1440" height="1024" fill="#f3f0e8"/><rect x="64" y="560" width="190" height="80" fill="#2b5"/></svg>';

/** Opens a page in one of its states. */
export async function open(page: Page, name: string) {
  const { path, says = {}, does } = PAGES[name];
  const answers = { ...ANSWERS, ...says };
  await page.unrouteAll();
  await page.route(`${HOST}/**`, async route => {
    const { pathname } = new URL(route.request().url());
    const json = (value: unknown) => route.fulfill(value === undefined ? { status: 404, json: { error: `there is no ${WORDS.word}` } } : { json: value });
    const file = pathname.startsWith('/-/') && pathname.slice(3);
    if (file) return route.fulfill({ body: readFileSync(join(WEB, file.endsWith('.woff2') ? `fonts/${file}` : file)), contentType: TYPES[file.split('.').pop() as 'js'] });
    if (!pathname.startsWith('/v1')) return route.fulfill({ body: readFileSync(join(WEB, 'page.html')), contentType: 'text/html' });
    if (pathname in answers) return json(answers[pathname]);
    const [, kind, id, part, what] = /^\/v1\/(\w+)\/([^/]+)(?:\/(\w+))?(?:\/([^/]+))?/.exec(pathname) ?? [];
    if (route.request().method() === 'POST') return json({ secret: `whsec_${WORDS.word}`, name: WORDS.long.slice(0, 60), key: WORDS.word, who: WORDS.long.slice(0, 200), link: `${HOST}/join/acme/${WORDS.word}` });
    if (kind === 'accounts') return json(answers[/\/(webhooks|deliveries)$/.exec(pathname)?.[1] ?? part]);
    if (kind === 'invitations') return json(answers.invitation);
    const recording = RECORDINGS[id];
    if (kind !== 'runs' || !recording) return json(undefined);
    if (part === 'events') return route.fulfill({ body: recorded(recording.tests, id !== 'running'), contentType: 'application/x-ndjson' });
    if (part === 'pictures') return what === 'missing.svg' ? json(undefined) : route.fulfill({ body: SCREEN, contentType: 'image/svg+xml' });
    return json(run(id, recording.about));
  });
  await page.goto(HOST + path);
  await expect(page.locator('h1').first()).toBeAttached();
  if (path.startsWith('/runs/') && RECORDINGS[path.slice(6).split('?')[0]].tests.length) await expect(page.locator('main li, nav li, nav summary').first()).toBeVisible();
  await does?.(page);
  // A run is drawn bit by bit. One that goes on is never still.
  await page.evaluate(() => new Promise<void>(done => {
    let still = setTimeout(done, 40);
    new MutationObserver(() => { clearTimeout(still); still = setTimeout(done, 40); }).observe(document.body, { childList: true, subtree: true });
    setTimeout(done, 400);
  }));
}
