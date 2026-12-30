// Stands between the browser and the server that EVERYTEST_SERVER names: it answers what the server cannot answer yet, and
// passes the rest on. The shop, its people and its runs are made up.
import { createServer, request as ask } from 'node:http';

const server = new URL(process.env.EVERYTEST_SERVER);
const MINUTE = 60_000;
const now = Date.now();

const mara = { name: 'Mara', kind: 'person' };
const agent = { name: 'fix-agent', kind: 'agent' };
const ci = { name: 'GitHub Actions', kind: 'ci' };

// The screens of the shop, drawn so that no picture has to be kept.
const box = (x, y, width, text, fill = '#fff') =>
  `<rect x="${x}" y="${y}" width="${width}" height="80" rx="8" fill="${fill}" stroke="#23483a"/><text x="${x + 24}" y="${y + 50}">${text}</text>`;
const SCREENS = {
  home: `<text x="64" y="200" font-size="64">Mugs</text>${box(64, 260, 420, 'Enamel mug, green', '#cfe3d6')}${box(524, 260, 420, 'Enamel mug, blue', '#cfdbe8')}`,
  cart: `<text x="64" y="200" font-size="64">Your cart</text><text x="64" y="290">1 enamel mug, green</text>${box(64, 520, 220, 'Check out', '#cfe3d6')}`,
  checkout: `<text x="64" y="200" font-size="64">Check out</text>${box(64, 300, 700, 'sample@tinmug.example')}${box(64, 560, 190, 'Pay now', '#cfe3d6')}`,
};
// One of a phone, too.
const PHONE = `<svg xmlns="http://www.w3.org/2000/svg" width="780" height="1688" viewBox="0 0 390 844" font-family="sans-serif" font-size="18" fill="#23483a"><rect width="390" height="844" fill="#faf8f3"/><text x="24" y="72" font-weight="bold">Tinmug</text><text x="24" y="130" font-size="30">Your orders</text><text x="24" y="180">1 enamel mug, green</text></svg>`;
const screen = name => name === 'phone' ? PHONE :
  `<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="1024" viewBox="0 0 1440 1024" font-family="sans-serif" font-size="28" fill="#23483a"><rect width="1440" height="1024" fill="#faf8f3"/><text x="64" y="80" font-weight="bold">Tinmug</text>${SCREENS[name]}</svg>`;

const find = "getByRole('button', { name: 'Place order' })";
const LOST = `locator.click: Timeout 5000ms exceeded.\nCall log:\n  - waiting for ${find}\n  no element matches`;
const TOTAL = "expect(locator).toHaveText(expected) failed\n\nLocator: getByRole('status')\nExpected: \"Delivery free\"\nReceived: \"Delivery $4.00\"";

const TESTS = [
  ['places an order', 'checkout.spec.ts', 14, 'lost'],
  ['pays with a saved card', 'checkout.spec.ts', 31, 'lost'],
  ['keeps a note for the driver', 'checkout.spec.ts', 48, 'lost'],
  ['has free delivery from $50', 'delivery.spec.ts', 9, 'total'],
  ['adds a mug', 'cart.spec.ts', 5],
  ['changes the quantity', 'cart.spec.ts', 18],
  ['removes a mug', 'cart.spec.ts', 27],
  ['finds by name', 'search.spec.ts', 4],
  ['finds a misspelled name', 'search.spec.ts', 12],
  ['says when nothing matches', 'search.spec.ts', 21],
  ['switches to French', 'language.spec.ts', 6, 'skipped'],
  ['lists the mugs', 'cli.spec.ts', 3, 'terminal'],
  ['shows the orders on a phone', 'phone.spec.ts', 5, 'phone'],
  ['rounds a price', 'price.spec.ts', 3, 'plain'],
].map(([title, file, line, ends = 'passed'], at) => ({ id: `${file}#${at}`, title, file, line, ends }));

/** The lines that one test writes. */
function played({ id, line, file, ends }, worker, at) {
  const lines = [{ event: 'began', test: id, attempt: 0, carries_on: false, at, worker }];
  if (ends === 'skipped') return [...lines, { event: 'ended', test: id, status: 'skipped', duration: 0, kept: false, errors: [], page_errors: [] }];
  let start = 0;
  let step = 0;
  const does = (title, duration, shows, error = null) => {
    step++;
    lines.push({ event: 'step_began', test: id, step, parent: 0, title, kind: 'pw:api', start, file, line: line + step });
    if (shows) lines.push({ event: 'screen', test: id, at: start + duration / 2, shows });
    lines.push({ event: 'step_ended', test: id, step, duration, error, kept: false });
    start += duration;
  };
  const errors = [];
  if (ends === 'terminal') {
    does("terminal.run('tinmug list')", 180, { text: '$ tinmug list\nEnamel mug, green   $14\nEnamel mug, blue    $14\n<b>not bold</b>' });
  } else if (ends === 'phone') {
    does("app.getByText('Orders').tap()", 640, { file: 'phone.svg' });
  } else if (ends === 'plain') {
    start = 2;
  } else {
    const asks = (at, url, status = 200) => lines.push({ event: 'request', test: id, start: at, duration: 42, method: 'GET', url: `http://localhost:4173${url}`, kind: 'fetch', status, error: null });
    asks(3, '/');
    asks(60, '/words.txt?of=the-checkout', ends === 'total' ? 404 : 200);
    does("page.goto('/')", 1100, { file: 'home.svg' });
    does("page.getByRole('link', { name: 'Enamel mug, green' }).click()", 420, { file: 'cart.svg' });
  }
  if (ends === 'lost' || ends === 'total') does("page.getByRole('button', { name: 'Check out' }).click()", 520, { file: 'checkout.svg' });
  if (ends === 'lost') {
    does("page.getByLabel('Email').fill('sample@tinmug.example')", 150);
    does(`page.${find}.click()`, 5000, undefined, LOST);
    errors.push({ message: LOST, file, line: line + step });
    const lines_ = ['heading "Check out"', 'textbox "Email"', 'button "Pay now"'];
    lines.push({ event: 'seen', test: id, view: {
      name: 'page', title: 'Check out', url: 'http://localhost:3000/checkout', size: [1440, 1024], lines: lines_,
      areas: [[64, 136, 320, 80], [64, 300, 700, 80], [64, 560, 190, 80]], similar: ['button "Pay now"'], similar_areas: [[64, 560, 190, 80]],
    } });
  }
  if (ends === 'total') {
    does("expect(page.getByRole('status')).toHaveText('Delivery free')", 2000, undefined, TOTAL);
    errors.push({ message: TOTAL, file, line: line + step });
  }
  lines.push({ event: 'ended', test: id, status: errors.length ? 'failed' : 'passed', duration: start, kept: ends === 'lost', errors, page_errors: [] });
  return lines;
}

/** The recording of a run, a line for each event. Without `isWhole` the last tests are still to come. */
function recorded(id, tests, isWhole = true) {
  const lines = [
    { event: 'run', version: 1, id, started: now, root: '/project', project: 'github.com/tinmug/shop', ...(id === 'r_214' && { pull: 'https://github.com/tinmug/shop/pull/12' }) },
    { event: 'found', tests: tests.map(({ id, title, file, line }) => ({ id, project: '', file, line, titles: ['shop', title], plugins: [] })) },
  ];
  const free = [900, 900];
  for (const [at, test] of tests.entries()) {
    const worker = free.indexOf(Math.min(...free));
    const told = played(test, worker, free[worker]);
    if (!isWhole && at >= tests.length - 4) {
      // In the middle of its first step.
      lines.push(...told.slice(0, 5));
      break;
    }
    lines.push(...told);
    free[worker] += told.at(-1).duration + 40;
  }
  if (isWhole) lines.push({ event: 'finished', passed: tests.every(({ ends }) => ends !== 'lost' && ends !== 'total'), duration: Math.max(...free), problem: null });
  return lines.map(line => JSON.stringify(line));
}

const good = TESTS.map(test => ({ ...test, ends: test.ends === 'terminal' ? 'terminal' : 'passed' }));
const run = (number, given) => ({ id: `r_${number}`, number, project: 'shop-web', branch: 'checkout-words', commit: 'a41c9e2', message: 'Say what the button does', by: mara, account: 'acme', tests: TESTS.length, done: TESTS.length, failed: 0, skipped: 0, state: 'passed', ...given });
const RUNS = new Map([
  run(216, { started: now - 1 * MINUTE, state: 'refused', done: 0, by: ci, why: 'acme has used 200 of 200 minutes this month. They start again on 1 January. Until then, run it on your own computer, or on a machine of yours with --on' }),
  run(215, { started: now - 2 * MINUTE, state: 'running', done: 10, by: agent }),
  run(214, { started: now - 9 * MINUTE, duration: 22_000, state: 'failed', failed: 4, skipped: 1, held: [{ test: TESTS[0].id, until: now + 15 * MINUTE }] }),
  run(213, { started: now - 40 * MINUTE, duration: 11_000, branch: 'main', message: undefined, by: ci }),
  run(212, { started: now - 41 * MINUTE, duration: 300, branch: 'main', tests: 0, done: 0, by: mara }),
  run(150, { started: now - 26 * 60 * MINUTE, duration: 11_000, branch: 'main', by: ci }),
  run(149, { started: now - 27 * 60 * MINUTE, state: 'stopped', done: 3, by: mara }),
].map(run => [run.id, run]));
const EVENTS = { r_214: recorded('r_214', TESTS), r_213: recorded('r_213', good), r_212: recorded('r_212', []), r_150: recorded('r_150', good), r_149: recorded('r_149', good, false) };

const PROJECTS = [{ id: 'shop-web', tests: 14, failing: 4 }, { id: 'tinmug-cli', tests: 12, failing: 0 }];
const USAGE = { used: 138, of: 200, renews: Date.UTC(2027, 0, 1), by: [{ ...agent, projects: { 'shop-web': 98 } }, { ...mara, projects: { 'shop-web': 32, 'tinmug-cli': 8 } }], limits: { runs: 2, minutes: 10, processors: 2, memory: 4, days: 7 }, stored: 48_200_000 };
const ME = {
  id: 'mara', name: 'Mara', canMakeTeam: true,
  accounts: [
    { id: 'mara', name: 'Mara', own: true, role: 'owner', people: 1, used: 5, of: 200 },
    { id: 'acme', name: 'Tinmug', role: 'owner', people: 4, used: 138, of: 200 },
    { id: 'look', name: 'Only looking', role: 'viewer', people: 2 },
  ],
};

// Every browser sees runs of its own: what one test does to a run is nothing to another.
const people = new Map();
function person(session) {
  if (!people.has(session)) people.set(session, { runs: structuredClone(RUNS), live: recorded('r_215', good, false), listens: new Set() });
  return people.get(session);
}

createServer(async (request, response) => {
  const { pathname, searchParams } = new URL(request.url, 'http://localhost');
  if (!pathname.startsWith('/v1') && !pathname.startsWith('/stand-in/')) {
    const passed = ask({ host: server.hostname, port: server.port, path: request.url, method: request.method, headers: request.headers }, answer => {
      response.writeHead(answer.statusCode, answer.headers);
      answer.pipe(response);
    });
    passed.on('error', () => response.destroy());
    return request.pipe(passed);
  }
  const answer = (value, status = 200) => response.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' }).end(JSON.stringify(value));
  const session = /session=([\w-]+)/.exec(request.headers.cookie)?.[1];
  if (pathname === '/v1') return answer({ version: '0.0.0', signIn: [{ id: 'github', name: 'GitHub' }, { id: 'gitlab', name: 'GitLab' }], minutes: { proven: 200, start: 50 } });
  if (pathname.startsWith('/v1/sign-in/')) {
    if (searchParams.has('port')) return answer({ way: pathname.split('/').at(-1), port: searchParams.get('port'), challenge: searchParams.get('challenge') });
    return response.writeHead(302, { location: searchParams.get('page'), 'set-cookie': `session=${crypto.randomUUID()}; HttpOnly; SameSite=Lax; Path=/` }).end();
  }
  if (!session) return answer({ error: 'you are not signed in' }, 401);
  const mine = person(session);
  if (pathname === '/v1/tokens' && request.method === 'DELETE') return response.writeHead(200, { 'content-type': 'application/json', 'set-cookie': 'session=; Max-Age=0; Path=/' }).end('null');
  if (pathname === '/v1/me') return answer(ME);

  const [, kind, id, part, file] = /^\/(?:v1|stand-in)\/(\w+)\/([^/]+)(?:\/(\w+))?(?:\/([^/]+))?$/.exec(pathname) ?? [];
  if (kind === 'accounts') {
    const isAcme = id === 'acme';
    if (part === 'projects') return answer(isAcme ? PROJECTS.map(({ id }) => ({ id })) : []);
    if (part === 'keys') return answer([]);
    if (part === 'usage') return answer(USAGE);
    if (part === 'fixes') return answer({ tests: 0, failing: 0, fixes: [], projects: isAcme ? PROJECTS : [] });
    if (part === 'runs') {
      const before = Number(searchParams.get('before') ?? Infinity);
      // Not more than four at once, so that there is something earlier.
      const limit = Math.min(4, Number(searchParams.get('limit')));
      const all = isAcme ? [...mine.runs.values()].filter(run => run.started < before && [null, run.project].includes(searchParams.get('project'))) : [];
      return answer({ runs: all.slice(0, limit), more: all.length > limit });
    }
  }
  const run = kind === 'runs' && mine.runs.get(id);
  if (!run) return answer({ error: `there is no ${request.method} ${pathname}` }, 404);
  if (pathname.startsWith('/stand-in/')) {
    // What a run that goes on does next: the connection breaks, its answers are short from now on, or its last tests end.
    if (part === 'break') for (const listener of mine.listens) listener.destroy();
    if (part === 'short') {
      mine.isShort = true;
      for (const listener of mine.listens) listener.end();
    }
    if (part === 'end') {
      const all = recorded(id, good);
      const more = all.slice(mine.live.length);
      mine.live = all;
      Object.assign(run, { state: 'passed', done: run.tests, duration: 11_000 });
      for (const listener of mine.listens) listener.end(more.map(line => `${line}\n`).join(''));
    }
    return answer({ listens: mine.listens.size });
  }
  if (part === undefined) return answer(run);
  if (part === 'stop' && request.method === 'POST') {
    Object.assign(run, { state: 'stopped', why: 'somebody stopped it' });
    for (const listener of mine.listens) listener.end();
    return answer(null);
  }
  if (part === 'pictures') return response.writeHead(200, { 'content-type': 'image/svg+xml' }).end(screen(file.replace('.svg', '')));
  if (part === 'events') {
    const lines = id === 'r_215' ? mine.live : (EVENTS[id] ?? []);
    response.writeHead(200, { 'content-type': 'application/x-ndjson' });
    response.write(lines.slice(Number(searchParams.get('from'))).map(line => `${line}\n`).join(''));
    if (run.state !== 'running' || mine.isShort) return response.end();
    mine.listens.add(response);
    return response.on('close', () => mine.listens.delete(response));
  }
  answer({ error: `there is no ${request.method} ${pathname}` }, 404);
}).listen(0, '127.0.0.1', function () { console.log(`listening on http://127.0.0.1:${this.address().port}`); });
