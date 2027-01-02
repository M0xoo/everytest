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
  tick: '<path d="M4 8.4 6.7 11.1 12 5.4"/>',
  cross: '<path d="m4.8 4.8 6.4 6.4m0-6.4-6.4 6.4"/>',
  dash: '<path d="M4.5 8h7"/>',
  warn: '<path d="M8 2.6 14 13.2H2zM8 6.6v3M8 11.4v.1"/>',
  link: '<path d="M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2-2a2.6 2.6 0 0 0-3.7-3.7l-.8.8M9.2 6.8a2.6 2.6 0 0 0-3.7 0l-2 2a2.6 2.6 0 0 0 3.7 3.7l.8-.8"/>',
  left: '<path d="m9.5 5-3 3 3 3"/>',
  right: '<path d="m6.5 5 3 3-3 3"/>',
  find: '<circle cx="7" cy="7" r="4"/><path d="m10 10 3.2 3.2"/>',
  play: '<path d="M5 3.2v9.6L12.8 8z" fill="currentColor"/>',
  pause: '<path d="M5.5 3.5v9M10.5 3.5v9" stroke-width="2.4"/>',
  copy: '<rect x="5.5" y="5.5" width="8" height="8" rx="1.6"/><path d="M10.5 3.3a.8.8 0 0 0-.8-.8H3.3a.8.8 0 0 0-.8.8v6.4a.8.8 0 0 0 .8.8"/>',
  clock: '<circle cx="8" cy="8" r="5.7"/><path d="M8 4.8V8l2.2 1.4"/>',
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
  // It breaks between its words only, and what is longer than a line can be scrolled.
  h('div', { class: 'command' }, h('code', {}, text.split(' ').flatMap((word, at) => [at > 0 && ' ', h('span', {}, word)])),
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

/** Sends a form, and says below it what is wrong. */
export function form(send, ...parts) {
  const wrong = h('p', { class: 'bad', role: 'alert' });
  const all = h('form', { class: 'fill', onsubmit: async event => {
    event.preventDefault();
    const button = $('button', all);
    button.disabled = true;
    wrong.textContent = '';
    try {
      await send(new FormData(all));
    } catch (error) {
      wrong.textContent = error.message;
    }
    button.disabled = false;
  } }, parts);
  return [all, wrong];
}

/** Asks before something that cannot be taken back. `work` runs when somebody says yes. `stops` are the keys that stop with it. */
export function sure(title, text, yes, work, stops = []) {
  const dialog = h('dialog', { 'aria-labelledby': 'sure', onclose: () => dialog.remove() }, h('h2', { id: 'sure' }, title), h('p', {}, text),
    stops.length > 0 && [h('p', {}, stops.length === 1 ? 'This key stops working:' : 'These keys stop working:'), h('ul', { class: 'stops' }, stops.map(key => h('li', {}, `${key.name}, for ${key.project}`)))],
    h('div', { class: 'row' }, h('button', { class: 'button', onclick: () => dialog.close() }, 'No'),
      h('button', { class: 'button main', onclick: doing(async () => {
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

const drawn = document.createElement('template');
drawn.innerHTML =
  '<svg viewBox="0 0 26 26" aria-hidden="true"><rect x="1" y="17" width="24" height="8" rx="2.5" fill="currentColor"/><rect x="3" y="4" width="8" height="11" rx="2" fill="currentColor"/><rect x="14.5" y="1" width="8" height="11" rx="2" fill="#ffc400"/></svg>';
/** Without `name` only the drawing is seen. */
export const logo = (href, name) => h('a', { class: 'logo', href, 'aria-label': name ? undefined : 'EveryTest' }, drawn.content.firstChild.cloneNode(true), name);

/** A page with one thing on it, for whoever is not in an account yet or has nothing to see here. */
export const alone = (title, ...parts) => show(title, h('main', { id: 'main', class: 'alone' }, logo('/', 'EveryTest'), h('h1', { tabindex: -1 }, title), parts));

/** The projects of an account, and how many tests fail in each. */
export async function projectsOf(account) {
  const [projects, { projects: tested }] = await Promise.all([ask(`/accounts/${account.id}/projects`), ask(`/accounts/${account.id}/fixes`)]);
  return projects.map(({ id }) => ({ id, failing: tested.find(project => project.id === id)?.failing ?? 0 }));
}

/** The runs of an account, or of one of its projects. */
export const runsOf = (account, project) => `/${account.id}${project === undefined ? '' : `?${new URLSearchParams({ project })}`}`;

const listOf = account => `list of ${account.id}`;
/** Keeps which runs somebody looks at in the address, and for the way back from one of them. */
export function keepList(account, given) {
  const kept = new URLSearchParams(Object.entries(given).filter(([, value]) => value));
  history.replaceState(null, '', `${location.pathname}${kept.size ? `?${kept}` : ''}`);
  sessionStorage.setItem(listOf(account), location.pathname + location.search);
}
/** The runs as somebody left them in this tab. */
export const listLeft = account => sessionStorage.getItem(listOf(account)) ?? runsOf(account);

/** From so many projects on they can be searched. */
const MANY = 8;

const fails = failing => failing > 0 && h('b', { title: `${count(failing, 'test')} ${failing === 1 ? 'fails' : 'fail'} in the newest runs of its branches` }, `${failing} failed`);
/** Says again how many tests fail in each project, without moving a link. */
export function recount(projects) {
  for (const { id, failing } of projects) {
    const link = $(`nav.projects [data-project="${CSS.escape(id)}"]`);
    link?.replaceChildren(...[link.firstChild, fails(failing)].filter(Boolean));
  }
}

/** Links to the runs of each project. `here` is the one that is open, or `''` for all of them. */
export function projectLinks(account, projects, here) {
  const link = (name, project, failing) => h('a', { href: runsOf(account, project), 'data-project': project, 'aria-current': here === (project ?? '') && 'page' }, h('span', {}, name), fails(failing));
  const all = projects.map(({ id, failing }) => link(id, id, failing));
  const find = projects.length >= MANY && h('label', { class: 'find' }, icon('find'), h('input', { type: 'search', placeholder: 'Find', title: 'Find a project', 'aria-label': 'Find a project', oninput: event => {
    for (const [at, { id }] of projects.entries()) all[at].hidden = !id.includes(event.target.value.trim().toLowerCase());
  } }));
  return h('nav', { class: 'projects', 'aria-label': 'Projects' }, projects.length !== 1 && link(projects.length ? 'All runs' : 'Runs'), find, all);
}

/** The left of every page of an account. `here` is the part that is open. */
export function side(me, account, projects, here, project) {
  const other = ({ id, name, own, people, used, of }) =>
    h('a', { href: `/${id}`, 'aria-current': id === account.id && 'true' },
      h('b', {}, name),
      h('small', {}, [own ? 'only you' : `${people} ${people === 1 ? 'person' : 'people'}`, of && `${number(used)} of ${number(of)} minutes`].filter(Boolean).join(', ')), id === account.id && icon('tick'));
  const menu = h('details', { class: 'switch' },
    h('summary', { title: [account.name, project].filter(Boolean).join(' / '), 'aria-label': `Your account and teams. Now: ${account.name}` }, h('span', {}, account.name, h('span', { class: 'open' }, ` / ${project || { runs: 'All runs', tests: 'Tests', keys: 'Projects and keys', webhooks: 'Webhooks', machines: 'Machines', people: 'Team' }[here] || 'New team'}`))),
    h('div', {}, me.accounts.map(other),
      me.canMakeTeam && h('a', { href: '/new-team' }, 'Make a team'),
      h('button', { onclick: doing(async () => { await ask('/tokens', { method: 'DELETE' }); location.href = '/sign-in'; }) }, 'Sign out')));
  addEventListener('click', event => { if (!menu.contains(event.target)) menu.open = false; });
  menu.addEventListener('keydown', event => {
    if (event.key !== 'Escape') return;
    menu.open = false;
    $('summary', menu).focus();
  });
  const part = (id, name, of = '') => h('a', { href: `/${account.id}/${id}${of}`, 'aria-current': id === here && 'page' }, name);
  return h('header', { class: 'side' }, h('div', { class: 'brand' }, logo('/'), menu), projectLinks(account, projects, project),
    h('nav', { class: 'rest', 'aria-label': 'Main' }, part('tests', 'Tests', project && `?${new URLSearchParams({ project })}`), part('keys', 'Projects and keys'), account.role === 'owner' && part('webhooks', 'Webhooks'), part('machines', 'Machines'), !account.own && part('people', 'Team')));
}

/** The right of it: a line on top, and what the page is about. */
export const panel = (bar, ...parts) => h('main', { id: 'main', class: 'panel' }, h('div', { class: 'bar' }, bar), parts);

/** What stands in the middle where there is nothing to show. */
export const middle = (name, title, ...parts) => h('div', { class: 'middle' }, name === 'dot' ? h('i', { class: 'dot' }) : icon(name), h('h2', {}, title), parts);

/** What a field for the name of a project or a team is like. */
export const NAME = { required: true, pattern: '[a-z0-9]([a-z0-9\\-]{0,37}[a-z0-9])?', title: 'At most 39 small letters, digits and -, with no - at the start or the end', autocomplete: 'off', autocapitalize: 'none', spellcheck: 'false' };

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

const SHORT = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
/** When something was, as short as a table wants it. */
export function when(time, now = Date.now()) {
  const minutes = Math.floor((now - time) / 60e3);
  if (minutes < 60) return minutes < 1 ? 'now' : `${minutes} min ago`;
  const said = day(time, now);
  return said === 'today' ? hour(time) : said === 'yesterday' ? 'Yesterday' : SHORT.format(time);
}

/** A length in milliseconds. */
export function long(ms) {
  if (ms < 999.5) return `${Math.round(ms)}ms`;
  if (ms < 59_950) return `${(ms / 1000).toFixed(ms < 9_995 ? 2 : 1)}s`;
  const seconds = Math.round(ms / 1000);
  return `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
}

/** What the server says of a run, as a sentence of its own. */
export const sentence = said => `${said[0].toUpperCase()}${said.slice(1)}${/[.!?]$/.test(said) ? '' : '.'}`;

export const number = value => value.toLocaleString('en');
export const count = (many, one, more = `${one}s`) => `${number(many)} ${many === 1 ? one : more}`;
/** On a phone everything is below each other. */
export const PHONE = matchMedia('(max-width: 700px)');
export const picture = (run, file) => `/v1/runs/${encodeURIComponent(run)}/pictures/${encodeURIComponent(file)}`;
