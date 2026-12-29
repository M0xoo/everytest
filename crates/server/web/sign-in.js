import { ask, h, icon, logo, show } from './page.js';

const NAMES = { github: 'GitHub', gitlab: 'GitLab', google: 'Google', microsoft: 'Microsoft' };
const LAST = 'last way to sign in';

/** Where to go afterwards: back to the command that opened this page, or to a page of this server. */
function onwards(given) {
  const on = new URLSearchParams();
  if (given.has('port') && given.has('challenge')) for (const key of ['port', 'challenge']) on.set(key, given.get(key));
  else on.set('page', given.get('page') ?? '/');
  return on;
}

export async function signIn() {
  const given = new URLSearchParams(location.search);
  const on = onwards(given);
  const { signIn: known, minutes } = await ask('');
  const ways = known.map(way => (typeof way === 'string' ? { id: way, name: NAMES[way] ?? way } : way));
  const last = ways.find(way => way.id === localStorage.getItem(LAST));
  const first = last ?? ways[0];
  const link = (way, look, ...said) =>
    h('a', { class: look, href: `/v1/sign-in/${encodeURIComponent(way.id)}?${on}`, onclick: () => localStorage.setItem(LAST, way.id) },
      way.id === 'github' && icon('github'), ...said);
  const others = ways.filter(way => way !== first);
  show('Sign in',
    h('header', {}, h('div', { class: 'wide' }, logo('/sign-in'))),
    h('main', { id: 'main', class: 'wide lead' },
      h('h1', {}, 'Hello. Who are you?'),
      on.has('port') && h('p', {}, 'This signs in the ', h('code', {}, 'everytest'), ' command on this computer. Go on only if you just started it.'),
      given.has('error') && h('p', { class: 'bad', role: 'alert' }, given.get('error')),
      first ? link(first, 'button big', `Go on with ${first.name}`) : h('p', {}, 'This server has no way to sign in yet. Its ', h('code', {}, 'server.yml'), ' says which there are.'),
      last && h('p', { class: 'soft' }, 'You used it last time on this computer.'),
      others.length > 0 && h('section', { class: 'others' }, h('h2', {}, 'Another way'), h('div', { class: 'row' }, others.map(way => link(way, 'button quiet', way.name)))),
      h('p', { class: 'soft note' },
        minutes && (minutes.start === minutes.proven || !ways.length ? `You get ${minutes.proven} minutes a month. `
          : `You get ${minutes.proven} minutes a month if your account at ${ways.map(way => way.name).join(' or ')} is at least 30 days old. Otherwise you start with ${minutes.start}. `),
        'We ask only for your public profile and e-mail address, never for your code.')));
}
