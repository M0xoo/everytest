// Who is in a team, what they may do, and who is invited.
import { $, ask, command, count, date, doing, h, panel, say, show, side, sure } from './page.js';

export const MAY = {
  viewer: 'see projects and runs, replay them, and copy a failure for an agent',
  member: 'also run tests, make projects, make keys for them and end their own keys',
  owner: 'also delete projects, end the keys of others and decide who is in the team',
};
const ROLES = Object.keys(MAY);
export const a = role => (role === 'owner' ? 'an' : 'a');

const choice = (role, given) => h('select', given, ROLES.map(one => h('option', { value: one, selected: one === role }, one)));

export async function people(server, me, account, projects) {
  const path = `/accounts/${account.id}`;
  const title = h('h1', { tabindex: -1 });
  const mine = h('p', { class: 'soft' });
  const members = h('ul', { class: 'table' });
  const invited = h('section', { class: 'chapter' });
  const last = h('section', { class: 'chapter' });

  const redraw = async () => draw(await ask(`${path}/members`));

  function person({ id, name, role, since, keys = [] }, isOwner, isLast) {
    const isMe = id === me.id;
    const become = async to => {
      try {
        await ask(`${path}/members/${encodeURIComponent(id)}`, { method: 'PATCH', body: { role: to } });
        say(`${name} is now ${a(to)} ${to}`);
      } finally {
        // Also when it is refused: what is shown is what the server says.
        await redraw();
      }
    };
    const change = event => {
      const to = event.target.value;
      if (!isMe && (to !== 'viewer' || !keys.length)) return doing(() => become(to))(event);
      event.target.value = role;
      if (isMe) return sure(`Become ${a(to)} ${to}?`, 'You are not an owner any more then. Only another owner can make you one again.', `Become ${a(to)} ${to}`, () => become(to), to === 'viewer' ? keys : []);
      sure(`Make ${name} a viewer?`, 'A viewer has no keys.', 'Make a viewer', () => become(to), keys);
    };
    const remove = () => sure(isMe ? `Leave ${account.name}?` : `Remove ${name}?`,
      isMe ? 'You do not see its runs any more. An owner can invite you again.' : `${name} does not see the runs of ${account.name} any more, at once.`,
      isMe ? 'Leave' : 'Remove', async () => {
        await ask(`${path}/members/${encodeURIComponent(id)}`, { method: 'DELETE' });
        if (isMe) return location.assign('/');
        await redraw();
        say(`${name} is removed`);
      }, keys);
    return h('li', {},
      h('p', {}, h('b', {}, name), ' ', h('small', {}, [isMe && (isLast ? 'you, the only owner' : 'you'), keys.length > 0 && `made the ${keys.length === 1 ? 'key' : 'keys'} ${keys.map(key => key.name).join(', ')}`].filter(Boolean).join(', '))),
      isOwner && !isLast ? choice(role, { 'aria-label': `Role of ${name}`, onchange: change }) : h('span', {}, role), h('span', {}, `since ${date(since)}`),
      (isMe || isOwner) && !isLast && h('button', { class: 'link', 'aria-label': isMe ? undefined : `Remove ${name}`, onclick: remove }, isMe ? 'Leave' : 'Remove'));
  }

  const waits = ({ id, who, how, role, ends }) => h('li', {},
    h('p', {}, h('b', {}, who), ' ', h('small', {}, how === 'mail' ? 'invited, whoever has the link' : `invited, with ${server.signIn.find(way => way.id === how)?.name ?? how}`)), h('span', {}, role), h('span', {}, `until ${date(ends)}`),
    h('button', { class: 'link', 'aria-label': `Take back the invitation of ${who}`, onclick: doing(async () => {
      await ask(`${path}/invitations/${encodeURIComponent(id)}`, { method: 'DELETE' });
      await redraw();
      $('h1').focus();
      say('The link does not work any more');
    }) }, 'Take back'));

  const made = h('div', { class: 'made', hidden: true });
  const form = h('form', { class: 'fill', onsubmit: async event => {
    event.preventDefault();
    const button = $('button', form);
    button.disabled = true;
    try {
      const { link, who } = await ask(`${path}/invitations`, { method: 'POST', body: Object.fromEntries(new FormData(form)) });
      await redraw();
      made.replaceChildren(h('p', { tabindex: -1 }, 'Send this link to ', h('b', {}, who), '. It works once, for 7 days, and is shown only now.'), h('div', { class: 'plainly' }, command(link)));
      made.hidden = false;
      $('p', made).focus();
      form.reset();
      hint();
    } catch (error) {
      say(error.message);
    }
    button.disabled = false;
  } },
  h('label', {}, 'Who', h('input', { name: 'who', required: true, maxlength: 200, size: 16, autocomplete: 'off', oninput: event => {
    // An address belongs to no way to sign in: those know people by their names there.
    if (event.target.value.includes('@')) form.elements.how.value = 'mail';
    hint();
  } })),
  h('label', {}, 'Sign in with', h('select', { name: 'how', onchange: () => hint() }, server.signIn.map(({ id, name }) => h('option', { value: id }, name)), h('option', { value: 'mail' }, 'anything, by mail'))),
  h('label', {}, 'Role', choice('member', { name: 'role' })),
  h('button', { class: 'button' }, 'Make the link'));

  let all = [];
  let invitations = [];
  const told = h('p', { class: 'soft hint' });
  /** What belongs into the first field, which depends on the second. */
  function hint() {
    const { how, who } = form.elements;
    const said = who.value.trim();
    const same = one => one.toLowerCase() === said.toLowerCase();
    const isMail = /^[^\s@]+@[^\s@]+$/.test(said);
    who.setCustomValidity(!said ? '' : invitations.some(one => one.how === how.value && same(one.who)) ? `${said} is invited already. To make a new link, take the old one back first.`
      : how.value === 'mail' ? (isMail ? '' : 'This is not an e-mail address.') : isMail ? 'For an e-mail address, choose “anything, by mail”.' : '');
    // Somebody else can have the same name at another way to sign in, so this only tells.
    if (all.some(({ name }) => same(name))) return void (told.textContent = `${said} is in the team already, unless this is somebody else with the same name.`);
    told.textContent = how.value === 'mail' ? 'Their e-mail address. Whoever has the link can join, with any way to sign in.' : `Their user name at ${how.selectedOptions[0].textContent}, not their e-mail address. Only they can join.`;
  }
  hint();

  function draw(now) {
    ({ members: all, invitations = [] } = now);
    hint();
    const owners = all.filter(member => member.role === 'owner');
    const role = all.find(member => member.id === me.id)?.role;
    const isOwner = role === 'owner';
    title.textContent = `${count(all.length, 'person', 'people')}${invitations.length ? `, ${invitations.length} invited` : ''}`;
    mine.textContent = `You are ${a(role)} ${role} of ${account.name}.`;
    members.replaceChildren(...all.map(member => person(member, isOwner, owners.length === 1 && owners[0] === member)));
    invited.hidden = last.hidden = !isOwner;
    if (!isOwner) return;
    invited.replaceChildren(h('h2', {}, 'Invite somebody'), form, told, made, invitations.length ? h('ul', { class: 'table' }, invitations.map(waits)) : '');
    last.replaceChildren(h('h2', {}, 'Delete the team'), h('p', { class: 'soft' }, `Everybody loses access to ${account.name}, and its name is free again.`),
      h('button', { class: 'button', onclick: () => sure(`Delete ${account.name}?`, 'This cannot be taken back.', 'Delete the team', async () => {
        await ask(path, { method: 'DELETE' });
        location.assign('/');
      }) }, 'Delete the team'));
  }

  draw(await ask(`${path}/members`));
  show('Team', side(me, account, projects, 'people'), panel(title, h('div', { class: 'body' },
    h('section', { class: 'chapter' }, mine, members), invited,
    h('details', { class: 'chapter' }, h('summary', {}, 'What each role can do'), h('dl', { class: 'facts' }, ROLES.map(role => [h('dt', {}, role), h('dd', {}, MAY[role])]))), last)));
}
