// Every page of the server is this one. The address says which it is.
import { allRuns, fixes } from './fixes.js';
import { join, newTeam } from './join.js';
import { keys } from './keys.js';
import { ask, h, header, logo, Refused, show } from './page.js';
import { people } from './people.js';
import { run } from './run.js';
import { signIn } from './sign-in.js';

const LAST = 'last account';

const nothing = (top, title, text) => show(title, top, h('main', { id: 'main', class: 'wide lead' }, h('h1', {}, title), h('p', {}, text), h('p', {}, h('a', { href: '/' }, 'What to fix'))));

async function open() {
  const [first, ...rest] = location.pathname.split('/').filter(Boolean).map(decodeURIComponent);
  if (first === 'sign-in' && !rest.length) return signIn();
  const [server, me] = await Promise.all([ask(''), ask('/me')]);
  const known = me.accounts.find(account => account.id === localStorage.getItem(LAST));
  let own = known ?? me.accounts.find(account => account.own) ?? me.accounts[0];
  // Whoever comes for the first time and is in a team sees the team, unless their own account is in use.
  const team = me.accounts.find(account => !account.own);
  if (first === undefined && !known && team && !(await ask(`/accounts/${own.id}/runs?limit=1`)).runs.length) own = team;
  if (first === 'runs' && rest.length === 1) return run(server, me, rest[0]);
  if (first === 'join' && rest.length === 2) return join(server, me, ...rest);
  if (first === 'new-team' && !rest.length) return newTeam(server, me, own);
  const account = first === undefined ? own : me.accounts.find(account => account.id === first);
  const view = { undefined: fixes, runs: allRuns, keys, people: account?.own ? undefined : people }[rest[0]];
  if (!account || !view || rest.length > 1) return nothing(header(me, own), 'There is no such page', 'It may be gone, or you may not see it with this account.');
  localStorage.setItem(LAST, account.id);
  return view(server, me, account);
}

open().catch(error => {
  const isGone = error instanceof Refused && error.status === 404;
  nothing(h('header', {}, h('div', { class: 'wide' }, logo('/'))), isGone ? 'There is no such page' : 'This page did not load', error.message);
  if (!(error instanceof Refused)) console.error(error);
});
