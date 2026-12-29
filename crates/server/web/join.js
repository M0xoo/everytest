// Making a team, and accepting an invitation to one.
import { $, alone, ask, doing, h, NAME, panel, projectsOf, Refused, show, side } from './page.js';
import { a, MAY } from './people.js';

export async function join(server, me, id, secret) {
  const mine = me.accounts.find(account => account.id === id && !account.own);
  if (mine) return alone(`You are in ${mine.name}`, h('p', {}, h('a', { href: `/${id}/people` }, 'Who is in it')));
  const path = `/invitations/${encodeURIComponent(id)}/${encodeURIComponent(secret)}`;
  const over = () => alone('This invitation is over', h('p', {}, 'A link works once, for 7 days, and an owner can take it back. Ask whoever sent it for a new one.'));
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
  alone(`${by} invites you to ${name}`,
    h('p', {}, `You will be ${a(role)} `, h('b', {}, role), `. ${{ viewer: 'Viewers', member: 'Members', owner: 'Owners' }[role]} can ${MAY[role]}.`),
    how !== 'mail' && h('p', { class: 'soft' }, `This invitation is for ${who}, with ${server.signIn.find(way => way.id === how)?.name ?? how}.`),
    h('button', { class: 'button main', onclick: doing(async () => {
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
  const projects = await projectsOf(account);
  const main = (title, ...parts) => show(title, side(me, account, projects), panel(h('h1', { tabindex: -1 }, title), h('div', { class: 'body' }, parts)));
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
      show(`${team.name} is made`, side(now, team, []), panel(h('h1', { tabindex: -1 }, `${team.name} is made`),
        h('div', { class: 'body' }, h('div', { class: 'row' }, h('a', { class: 'button main', href: `/${team.id}/people` }, 'Invite people'), h('a', { class: 'button', href: `/${team.id}` }, 'Send a run')))));
      $('h1').focus();
    } catch (error) {
      wrong.textContent = error.message;
      button.disabled = false;
    }
  } },
  h('label', {}, 'Name of the team', h('input', { name: 'id', size: 24, ...NAME })),
  h('button', { class: 'button main' }, 'Make the team'));
  main('Make a team', form, wrong);
}
