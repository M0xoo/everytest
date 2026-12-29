// What all pages are made of. Text goes in as text, never as HTML: names and errors come from other people.
export const $ = (selector, inside = document) => inside.querySelector(selector);
export const $$ = (selector, inside = document) => [...inside.querySelectorAll(selector)];

export function h(name, given = {}, ...children) {
  const element = document.createElement(name);
  for (const [key, value] of Object.entries(given)) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith('on')) element.addEventListener(key.slice(2), value);
    else if (key === 'style') for (const [property, to] of Object.entries(value)) element.style.setProperty(property, to);
    else element.setAttribute(key, value === true ? '' : value);
  }
  element.append(...children.flat(9).filter(child => child !== undefined && child !== null && child !== false));
  return element;
}

const ICONS = {
  tick: '<path d="m3.5 8.5 3 3 6-7"/>',
  cross: '<path d="m4 4 8 8m0-8-8 8"/>',
  play: '<path d="M5 3.2v9.6L12.8 8z" fill="currentColor"/>',
  pause: '<path d="M5.5 3.5v9M10.5 3.5v9" stroke-width="2.4"/>',
  copy: '<rect x="5.5" y="5.5" width="8" height="8" rx="1.6"/><path d="M10.5 3H4.2C3.5 3 3 3.5 3 4.2v6.3"/>',
  person: '<circle cx="8" cy="5.4" r="2.6"/><path d="M3 13.4c.6-2.6 2.5-3.9 5-3.9s4.4 1.3 5 3.9"/>',
  agent: '<path d="m3.5 4.5 3.5 3.5-3.5 3.5M8.5 11.8h4.2"/>',
  ci: '<path d="M12.9 6A5.2 5.2 0 0 0 3.3 5.7M3.1 10a5.2 5.2 0 0 0 9.6.3M3 2.9v2.9h2.9M13 13.1v-2.9h-2.9"/>',
  stop: '<rect x="4" y="4" width="8" height="8" rx="1" fill="currentColor"/>',
  clock: '<circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2 1.3"/>',
  github: '<path fill="currentColor" stroke="none" d="M8 .8a7.3 7.3 0 0 0-2.3 14.2c.4.1.5-.2.5-.4v-1.3c-2 .4-2.5-.9-2.5-.9-.3-.8-.8-1.1-.8-1.1-.7-.4 0-.4 0-.4.7 0 1.1.8 1.1.8.7 1.1 1.7.8 2.1.6.1-.5.3-.8.5-1-1.6-.2-3.3-.8-3.3-3.6 0-.8.3-1.5.8-2-.1-.2-.4-1 .1-2 0 0 .6-.2 2 .7a7 7 0 0 1 3.7 0c1.4-.9 2-.7 2-.7.4 1 .2 1.8.1 2 .5.5.8 1.2.8 2 0 2.8-1.7 3.4-3.3 3.6.2.2.5.7.5 1.3v2c0 .2.1.5.5.4A7.3 7.3 0 0 0 8 .8z"/>',
};

export function icon(name) {
  const holder = document.createElement('template');
  holder.innerHTML = `<svg class="icon" viewBox="0 0 16 16" aria-hidden="true">${ICONS[name]}</svg>`;
  return holder.content.firstChild;
}

export class Refused extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

/** Asks the server. Whoever is not signed in goes to sign in, and comes back here. */
export async function ask(path, { method = 'GET', body } = {}) {
  const answer = await fetch(`/v1${path}`, {
    method,
    headers: body ? { 'content-type': 'application/json' } : {},
    body: body && JSON.stringify(body),
  });
  if (answer.status === 401) {
    location.replace(`/sign-in?page=${encodeURIComponent(location.pathname + location.search)}`);
    return new Promise(() => {});
  }
  if (!answer.ok) {
    const { error } = await answer.json().catch(() => ({}));
    throw new Refused(answer.status, error ?? `The server answers ${answer.status}.`);
  }
  return answer.json();
}

let quiet;
/** Says something for a moment, also to those who listen to the page. */
export function say(text) {
  const said = $('.said') ?? document.body.appendChild(h('p', { class: 'said', role: 'status' }));
  said.textContent = text;
  said.classList.add('on');
  clearTimeout(quiet);
  quiet = setTimeout(() => said.classList.remove('on'), 2500);
}

export async function copy(text, done = 'Copied') {
  try {
    await navigator.clipboard.writeText(text);
    say(done);
  } catch {
    say('Your browser does not let this page copy. Select the text instead.');
  }
}

export const command = text =>
  h('div', { class: 'command' }, h('code', {}, text),
    h('button', { 'aria-label': `Copy: ${text}`, onclick: () => copy(text) }, icon('copy'), h('span', {}, 'Copy')));

/** Does what a button is for. Until that is done the button cannot be pressed again; what goes wrong is said. */
export const doing = work => async event => {
  const button = event.currentTarget;
  button.disabled = true;
  try {
    await work(event);
  } catch (error) {
    say(error.message);
  } finally {
    button.disabled = false;
  }
};

/** Asks before something that cannot be taken back. `work` runs when somebody says yes. `stops` are the keys that stop with it. */
export function sure(title, text, yes, work, stops = []) {
  const dialog = h('dialog', { 'aria-labelledby': 'sure', onclose: () => dialog.remove() }, h('h2', { id: 'sure' }, title), h('p', {}, text),
    stops.length > 0 && [h('p', {}, stops.length === 1 ? 'This key stops working:' : 'These keys stop working:'), h('ul', { class: 'stops' }, stops.map(key => h('li', {}, `${key.name}, for ${key.project}`)))],
    h('div', { class: 'row' }, h('button', { class: 'button quiet', onclick: () => dialog.close() }, 'No'),
      h('button', { class: 'button', onclick: doing(async () => {
        try {
          await work();
        } finally {
          dialog.close();
          // What had the focus before may be gone by now.
          if (dialog.contains(document.activeElement) || document.activeElement === document.body) $('h1').focus();
        }
      }) }, yes)));
  document.body.append(dialog);
  dialog.showModal();
}

/** Shows a page: what is on it, and what the tab is called. */
export function show(title, ...parts) {
  document.title = `${title} · EveryTest`;
  document.body.replaceChildren(h('a', { class: 'skip', href: '#main' }, 'Skip to the content'), ...parts.flat());
}

export const logo = href => {
  const drawn = document.createElement('template');
  drawn.innerHTML =
    '<svg viewBox="0 0 26 26" aria-hidden="true"><rect x="1" y="17" width="24" height="8" rx="2.5" fill="currentColor"/><rect x="3" y="4" width="8" height="11" rx="2" fill="currentColor"/><rect x="14.5" y="1" width="8" height="11" rx="2" fill="#ffc400"/></svg>';
  return h('a', { class: 'logo', href }, drawn.content.firstChild, 'EveryTest');
};

/** The top of every page of an account. `here` is the part that is open. */
export function header(me, account, here, fixes) {
  const part = (id, name, href, ...more) => h('a', { href, 'aria-current': id === here && 'page' }, name, ...more);
  const other = ({ id, name, own, people, used, of }) =>
    h('a', { href: `/${id}`, 'aria-current': id === account?.id && 'true' },
      h('b', {}, name),
      h('small', {}, [own ? 'only you' : `${people} ${people === 1 ? 'person' : 'people'}`, of && `${used} of ${of} minutes`].filter(Boolean).join(', ')), id === account?.id && icon('tick'));
  const menu = h('details', { class: 'switch' },
    h('summary', { 'aria-label': `Your account and teams. Now: ${account?.name ?? me.name}` }, account?.name ?? me.name),
    h('div', {}, me.accounts.map(other),
      me.canMakeTeam && h('a', { href: '/new-team' }, 'Make a team'),
      h('button', { onclick: doing(async () => { await ask('/tokens', { method: 'DELETE' }); location.href = '/sign-in'; }) }, 'Sign out')));
  addEventListener('click', event => { if (!menu.contains(event.target)) menu.open = false; });
  menu.addEventListener('keydown', event => {
    if (event.key !== 'Escape') return;
    menu.open = false;
    $('summary', menu).focus();
  });
  return h('header', {}, h('div', { class: 'wide' }, logo('/'),
    account && h('nav', { 'aria-label': 'Main' },
      part('fixes', 'To fix', `/${account.id}`, fixes ? h('b', {}, fixes) : null),
      part('runs', 'Runs', `/${account.id}/runs`),
      part('keys', 'Projects and keys', `/${account.id}/keys`),
      !account.own && part('people', 'Team', `/${account.id}/people`)),
    menu));
}

export const who = ({ name, kind }) => h('span', { class: 'who' }, icon(kind), name, kind !== 'person' && h('small', {}, kind === 'ci' ? 'CI' : 'agent'));

const DAY = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
const HOUR = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });

/** The day, as people say it. */
export function day(time, now = Date.now()) {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (time >= midnight) return 'today';
  // An hour less than two midnights apart can still be the day before, when the clocks change.
  if (time >= new Date(midnight - 12 * 3600e3).setHours(0, 0, 0, 0)) return 'yesterday';
  return DAY.format(time);
}
const DATE = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'long' });
const YEAR = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
/** The year is said if it is another one. */
export const date = time => (new Date(time).getFullYear() === new Date().getFullYear() ? DATE : YEAR).format(time);
export const hour = time => HOUR.format(time);

/** A length in milliseconds. */
export function long(ms) {
  if (ms < 999.5) return `${Math.round(ms)} ms`;
  if (ms < 59_950) return `${(ms / 1000).toFixed(ms < 9_995 ? 2 : 1)} s`;
  const seconds = Math.round(ms / 1000);
  return `${Math.floor(seconds / 60)} min ${seconds % 60} s`;
}

/** What the server says of a run, as a sentence of its own. */
export const sentence = said => `${said[0].toUpperCase()}${said.slice(1)}${/[.!?]$/.test(said) ? '' : '.'}`;

/** A sentence with a marker over what stands in “…”. */
export const marked = sentence => sentence.split(/(“[^”]*”)/).filter(Boolean).map(part => (part.startsWith('“') ? h('mark', {}, part) : part));
