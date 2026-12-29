// Making a team, and accepting an invitation to one.
import { $, ask, doing, h, header, logo, Refused, show } from './page.js';
import { a, MAY } from './people.js';

export async function join(server, me, id, secret) {
  const top = h('header', {}, h('div', { class: 'wide' }, logo('/')));
  const page = (title, ...parts) => show(title, top, h('main', { id: 'main', class: 'wide lead' }, h('h1', {}, title), parts));
  const mine = me.accounts.find(account => account.id === id && !account.own);
  if (mine) return page(`You are in ${mine.name}`, h('p', {}, h('a', { href: `/${id}/people` }, 'Who is in it')));
  const path = `/invitations/${encodeURIComponent(id)}/${encodeURIComponent(secret)}`;
  const over = () => page('This invitation is over', h('p', {}, 'A link works once, for 7 days, and an owner can take it back. Ask whoever sent it for a new one.'));
  const isOver = error => error instanceof Refused && error.status === 404;
  let invited;
  try {
    invited = await ask(path);
  } catch (error) {
    if (isOver(error)) return over();
    throw error;
  }
  const { name, by, who, how, role } = invited;
  const wrong = h('p', { class: 'bad', role: 'alert' });
  const other = h('button', { class: 'link', hidden: true, onclick: doing(async () => {
    await ask('/tokens', { method: 'DELETE' });
    location.assign(`/sign-in?${new URLSearchParams({ page: location.pathname })}`);
  }) }, 'Sign in as somebody else');
  page(`${by} invites you to ${name}`,
    h('p', {}, `You will be ${a(role)} `, h('mark', {}, role), `. ${{ viewer: 'Viewers', member: 'Members', owner: 'Owners' }[role]} can ${MAY[role]}.`),
    how !== 'mail' && h('p', { class: 'soft' }, `This invitation is for ${who}, with ${server.signIn.find(way => way.id === how)?.name ?? how}.`),
    h('button', { class: 'button big', onclick: doing(async () => {
      try {
        await ask(path, { method: 'POST' });
        location.assign(`/${id}/people`);
      } catch (error) {
        if (isOver(error)) return over();
        wrong.textContent = error.message;
        if (error.status === 403) wrong.append(` You are signed in as ${me.name}. If that is right, ask ${by} for a new link.`);
        other.hidden = error.status !== 403;
      }
    }) }, `Join as ${me.name}`), wrong, other);
}

export async function newTeam(server, me, account) {
  const main = (title, ...parts) => show(title, header(me, account), h('main', { id: 'main', class: 'wide' }, h('section', { class: 'lead' }, h('h1', { tabindex: -1 }, title), parts)));
  if (!me.canMakeTeam) return main('You have made a team already', h('p', {}, 'One person can make one. To make another, delete the first.'));
  const wrong = h('p', { class: 'bad', role: 'alert' });
  const form = h('form', { class: 'fill', onsubmit: async event => {
    event.preventDefault();
    const button = $('button', form);
    button.disabled = true;
    wrong.textContent = '';
    try {
      const team = await ask('/accounts', { method: 'POST', body: { id: $('input', form).value } });
      const now = await ask('/me');
      show(`${team.name} is made`, header(now, team), h('main', { id: 'main', class: 'wide lead' }, h('h1', { tabindex: -1 }, `${team.name} is made`),
        h('p', {}, 'Invite people, or make its first project and send a run.'),
        h('div', { class: 'row next' }, h('a', { class: 'button', href: `/${team.id}/people` }, 'Invite people'), h('a', { class: 'button quiet', href: `/${team.id}` }, 'Send a run'))));
      $('h1').focus();
    } catch (error) {
      wrong.textContent = error.message;
      button.disabled = false;
    }
  } },
  h('p', {}, 'The team is called ', h('input', { name: 'id', required: true, size: 14, pattern: '[a-z0-9]([a-z0-9\\-]{0,37}[a-z0-9])?', title: 'At most 39 small letters, digits and -, with no - at the start or the end', autocomplete: 'off', autocapitalize: 'none', spellcheck: 'false', 'aria-label': 'The name of the team' }), '. You are its owner.'),
  h('button', { class: 'button' }, 'Make the team'));
  main('Make a team', h('p', {}, 'Its people share projects and see each other’s runs. One person can make one team.'), form, wrong);
}
