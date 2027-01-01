#!/usr/bin/env node
// A whole browser in the place of `chromium`: the Chrome of this computer, without a window.
import { createInterface } from 'node:readline';
import { Chrome } from './chrome.mjs';
import { Page, fail } from './page.mjs';

const ACTIONS = {
  goto: 'Opens an address', reload: 'Loads the page again', traverse: 'Goes back or forward', wait_for_load: 'Waits until the page has loaded',
  title: 'The title of the page', content: 'The page as HTML', evaluate: 'Runs a function in the page', wait_for_function: 'Waits until a function in the page is true',
  click: 'Clicks an element', hover: 'Points at an element', fill: 'Fills in a field', press: 'Presses a key', focus: 'Focuses an element', select: 'Chooses options of a select',
  types_secret: 'Whether the focus is where a password goes', mouse_move: 'Moves the pointer', mouse_down: 'Presses a button', mouse_up: 'Lets go of a button',
  key_down: 'Presses a key and holds it', key_up: 'Lets go of a key', insert_text: 'Puts in text without keys', blur: 'Takes the focus away', scroll_into_view: 'Scrolls to an element', wheel: 'Turns the wheel',
  read: 'Reads something of an element', wait_for: 'Waits for an element', expect: 'Checks something, and waits until it holds', screenshot: 'Takes a picture',
  set_viewport: 'Changes the size of the page', add_init_script: 'Runs a script before those of each page',
  new_page: 'Opens another page', close_page: 'Closes a page', cookies: 'The cookies of the session', add_cookie: 'Adds a cookie',
};
const HELLO = {
  name: 'chromium', version: '1.0.0', protocol: 1, kinds: ['browser'],
  options: [
    { name: 'settings', description: 'What a page is like: its viewport, locale, time zone and so on' },
    { name: 'isolate', description: 'Whether every test gets a context of its own. It always does here' },
    { name: 'downloads', description: 'Where downloads go. This browser refuses them' },
    { name: 'holds_windows', description: 'Whether new windows wait. This browser does not tell about those that a page opens' },
  ],
  actions: Object.entries(ACTIONS).map(([name, description]) => ({ name, description })),
};

const out = message => process.stdout.write(`${JSON.stringify(message)}\n`);
const sessions = new Map();
let starting;

/// One Chrome for all sessions, started when the first is on its way, and again if it went away.
async function chrome() {
  if (starting && (await starting.catch(() => ({ gone: true }))).gone) {
    const old = starting;
    starting = undefined;
    await old.then(one => one.stop(), () => {});
  }
  starting ??= Chrome.start().then(async one => {
    one.agent = (await one.send('Browser.getVersion')).userAgent;
    return one;
  });
  return starting;
}

async function open(id, { settings, options }) {
  const wanted = settings ?? options?.settings ?? {};
  const browser = await chrome();
  const { browserContextId: context } = await browser.send('Target.createBrowserContext', { disposeOnDetach: true });
  const session = { browser, context, pages: [], settings: wanted, scripts: [] };
  try {
    await browser.send('Browser.setDownloadBehavior', { behavior: 'deny', browserContextId: context });
    await add(id, session);
  } catch (error) {
    await browser.send('Target.disposeBrowserContext', { browserContextId: context }).catch(() => {});
    throw error;
  }
  sessions.set(id, session);
  return id;
}

/// Pages keep their number, also when one before them is closed.
async function add(id, session) {
  const number = session.pages.push(null) - 1;
  session.pages[number] = await Page.open(session.browser, session.context, session.settings, url => out({ event: 'url', session: id, data: { url, page: number } }));
  return number;
}

async function call(id, action, params, phases) {
  if (!Object.hasOwn(ACTIONS, action)) throw fail('unsupported', `this browser has no action '${action}'`);
  const session = sessions.get(id);
  if (!session) throw fail('closed', 'the session is gone');
  const all = session.context;
  if (action === 'new_page') return add(id, session);
  if (action === 'cookies') return (await session.browser.send('Storage.getCookies', { browserContextId: all })).cookies.map(({ name, value, domain, path, expires, httpOnly, secure, sameSite }) => ({ name, value, domain, path, expires, httpOnly, secure, sameSite: sameSite ?? 'Lax' }));
  if (action === 'add_cookie') {
    const { expires, ...cookie } = params.cookie;
    await session.browser.send('Storage.setCookies', { browserContextId: all, cookies: [expires >= 0 ? { ...cookie, expires } : cookie] });
    return null;
  }
  const number = params.page ?? 0;
  const page = session.pages[number];
  if (!page) throw fail('closed', 'the page is closed');
  if (action === 'close_page') { session.pages[number] = null; await page.close(); return null; }
  return page[action](params, { timeout: params.timeout ?? 30_000 }, phases, (event, data) => out({ session: id, event, data }));
}

async function answer({ id, method, session, action, params }, phases) {
  switch (method) {
    case 'hello': return HELLO;
    case 'prepare': if (params?.sessions > 0) await chrome(); return null;
    case 'open': return open(id, params ?? {});
    case 'call': return call(session, action, params ?? {}, phases);
    case 'close': {
      const open = sessions.get(session);
      sessions.delete(session);
      if (open) await open.browser.send('Target.disposeBrowserContext', { browserContextId: open.context }).catch(() => {});
      return null;
    }
    case 'shutdown': setImmediate(end); return null;
    default: return null;
  }
}

const busy = new Set();
async function handle(line) {
  const request = JSON.parse(line);
  const read = performance.now();
  const phases = [];
  let reply;
  try {
    reply = { result: (await answer(request, phases)) ?? null };
  } catch (error) {
    reply = { error: { code: error.code ?? 'internal', message: String(error.message).split('\n')[0] } };
  }
  const now = performance.now();
  out({ id: request.id, ...reply, ...(phases.length && { phases: phases.map(({ kind, from, end = now, detail }) => ({ kind, at: Math.max(0, Math.round(from - read)), ms: Math.round(end - from), detail })) }) });
}

let ending;
function end() {
  return (ending ??= (async () => {
    // What still runs gets a moment, and Chrome ends in any case.
    await Promise.race([Promise.allSettled(busy), new Promise(resolve => setTimeout(resolve, 4000))]);
    if (starting) await starting.then(one => one.stop(), () => {});
    process.exit(0);
  })());
}
for (const signal of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(signal, end);
process.stdout.on('error', end);

createInterface({ input: process.stdin }).on('line', line => {
  const work = handle(line);
  busy.add(work);
  work.finally(() => busy.delete(work));
}).on('close', end);
