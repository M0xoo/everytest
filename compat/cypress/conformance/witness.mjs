// What a test did, as the application saw it: no word of it comes from the tool that ran the test.
import { appendFileSync, existsSync, globSync, readFileSync, rmSync } from 'node:fs';
import { basename, join } from 'node:path';

const directory = import.meta.dirname;
const WRITTEN = join(directory, 'cypress/written');
const PICTURES = join(directory, 'cypress/screenshots');
const HEADERS = ['accept', 'authorization', 'content-type', 'cookie', 'x-given'];
// Cypress keeps notes of its own among the cookies.
const ownCookies = (text) => text.split('; ').filter((one) => one && !one.startsWith('__cypress')).sort().join('; ');

const pages = new Map();
let last = 0;

const write = (entry) => process.env.EFFECTS && appendFileSync(process.env.EFFECTS, `${JSON.stringify(entry)}\n`);

/** Writes down a request that says which test it is for. */
export function witness(request, url, body) {
  const test = url.searchParams.get('for');
  if (!test) return;
  if (url.pathname === '/seen') return write({ for: test, ...JSON.parse(body) });
  const headers = Object.fromEntries(HEADERS.filter((name) => request.headers[name]).map((name) => [name, request.headers[name]]));
  // What a browser takes for a page and for a picture depends on its version.
  if (/image\/avif/.test(headers.accept)) headers.accept = headers.accept.startsWith('text/html') ? 'as for a page' : 'as for a picture';
  // Some versions of Cypress send an empty one.
  if (headers.cookie !== undefined) headers.cookie = ownCookies(headers.cookie) || undefined;
  // The first one only begins the time: what came before it was another test.
  const waited = url.pathname === '/effect/later' && !url.searchParams.has('first') ? { waited: Date.now() - last >= 400 } : {};
  last = Date.now();
  write({ for: test, request: [request.method, url.pathname + url.search, headers, body], ...waited });
}

/** Runs in the page, before anything else there, and tells the server what the page gets. */
const recorder = (test, page) => {
  document.currentScript.remove();
  const { sendBeacon } = Navigator.prototype;
  let count = 0;
  const say = (...what) => sendBeacon.call(navigator, `/seen?for=${test}`, JSON.stringify({ page, count: count++, what }));
  const nameOf = (target) => (target === document ? 'document' : target === window ? 'window' : target.id || target.localName);
  const stored = () => ({
    cookie: document.cookie.split('; ').filter((one) => one && !one.startsWith('__cypress')).sort(),
    local: Object.entries(localStorage).sort(),
    session: Object.entries(sessionStorage).sort(),
  });
  const now = Date.now();
  say('opened', { ...stored(), size: [innerWidth, innerHeight], now: now < 1e10 ? now : 'today' });
  const TOLD = {
    keyboard: ['keydown', 'keypress', 'keyup'],
    mouse: ['pointerover', 'pointerdown', 'pointerup', 'mouseover', 'mousemove', 'mousedown', 'mouseup', 'click', 'dblclick', 'auxclick', 'contextmenu'],
    field: ['beforeinput', 'input', 'change'],
    other: ['focus', 'blur', 'submit', 'reset', 'made-up'],
  };
  const DETAILS = {
    keyboard: (event) => [event.key, event.code, event.ctrlKey, event.shiftKey, event.altKey, event.metaKey],
    mouse: (event) => [event.button, event.buttons, Math.round(event.clientX), Math.round(event.clientY), event.detail],
    field: ({ target, data }) => [data ?? null, target.type === 'file' ? [...target.files].map(({ name, size, type }) => [name, size, type]) : target.value, target.checked ?? null],
    other: () => [],
  };
  for (const [kind, types] of Object.entries(TOLD)) {
    for (const type of types) window.addEventListener(type, (event) => say(type, nameOf(event.target), ...DETAILS[kind](event)), true);
  }
  window.addEventListener('resize', () => say('resize', innerWidth, innerHeight));
  document.addEventListener('scroll', ({ target }) => {
    const { scrollLeft, scrollTop } = target === document ? document.scrollingElement : target;
    say('scroll', nameOf(target), Math.round(scrollLeft), Math.round(scrollTop));
  }, true);
  window.reach = (...given) => (say('reached', ...given), given.length);
  window.ask = async (path, options) => {
    const answer = await fetch(path, options).catch(({ name }) => ({ status: name, text: () => '' }));
    say('answered', answer.status, await answer.text());
  };
  if (new URLSearchParams(location.search).has('ticks')) setInterval(() => say('tick', Date.now()), 1000);
};

/** A page that reports to the server. */
export function watched(test) {
  const page = (pages.get(test) ?? 0) + 1;
  pages.set(test, page);
  return `<script>(${recorder})(${JSON.stringify(test)}, ${page})</script>`;
}

/** What the reporters in `options/` write, for a later run there to read. */
export const forget = () => rmSync(join(directory, 'options/cypress/written'), { recursive: true, force: true });

export function begin(path) {
  for (const old of [path, WRITTEN, PICTURES]) rmSync(old, { recursive: true, force: true });
  pages.clear();
}

/** For each test: the requests in their order, what each page got in its order, and the files. */
export function seenIn(path) {
  const effects = {};
  const of = (test) => (effects[test] ??= { requests: [], pages: {}, node: [], files: {} });
  const lines = existsSync(path) ? readFileSync(path, 'utf8').split('\n').filter(Boolean) : [];
  for (const { for: test, page, count, what, request, waited, node } of lines.map((line) => JSON.parse(line))) {
    const effect = of(test);
    if (request) effect.requests.push([...request, ...(waited === undefined ? [] : [waited])]);
    else if (node !== undefined) effect.node.push(node);
    else (effect.pages[page] ??= [])[count] = what;
  }
  // Whether the window gets the focus again depends in Cypress on the test before.
  for (const { pages: all } of Object.values(effects)) for (const [page, told] of Object.entries(all)) {
    const rest = told.filter(([kind, target]) => !(['focus', 'blur'].includes(kind) && target === 'window'));
    // The browser tells of scrolling when it draws, which is by chance before or after what a command does next: they are compared on their own.
    all[page] = [...rest.filter(([kind]) => kind !== 'scroll'), ...rest.filter(([kind]) => kind === 'scroll')];
  }
  for (const file of globSync('**/*.*', { cwd: WRITTEN })) of(basename(file).split('.')[0]).files[file] = readFileSync(join(WRITTEN, file)).toString('base64');
  for (const file of globSync('**/effects.cy.js/*.png', { cwd: PICTURES })) {
    if (file.includes('(failed)')) continue;
    const picture = readFileSync(join(PICTURES, file));
    of(basename(file).split(/[. ]/)[0]).files[basename(file)] = [picture.readUInt32BE(16), picture.readUInt32BE(20)];
  }
  return effects;
}
