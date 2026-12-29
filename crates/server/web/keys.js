// The projects of an account, and the keys for what cannot sign in.
import { $, ask, command, date, day, h, header, hour, say, show, sure } from './page.js';
import { count } from './fixes.js';

/** What a field for a day wants, in the time of whoever looks. */
function field(days) {
  const day = new Date();
  day.setDate(day.getDate() + days);
  return [day.getFullYear(), day.getMonth() + 1, day.getDate()].map(part => String(part).padStart(2, '0')).join('-');
}

export async function keys(server, me, account) {
  const path = `/accounts/${account.id}`;
  const isMember = account.role !== 'viewer';
  const isOwner = account.role === 'owner';
  const title = h('h1', { tabindex: -1 });
  const list = h('ul', { class: 'sentences' });
  const keyList = h('ul', { class: 'sentences' });
  const made = h('div', { class: 'made', hidden: true });
  const choice = h('select', { name: 'project', 'aria-label': 'Its project' });

  const load = () => Promise.all([ask(`${path}/projects`), isMember ? ask(`${path}/keys`) : []]);
  const redraw = async () => draw(...await load());
  async function gone(said) {
    made.hidden = true;
    await redraw();
    say(said);
  }

  const project = ({ id, minutes }, keys) => h('li', {}, h('p', {}, h('b', {}, id)),
    h('small', {}, h('code', {}, `${account.id}/${id}`), minutes !== undefined && ` may use ${minutes} ${minutes === 1 ? 'minute' : 'minutes'} a month`),
    isOwner && h('button', { class: 'link', 'aria-label': `Delete ${id}`, onclick: () => sure(`Delete ${id}?`, 'This cannot be taken back.', 'Delete', async () => {
      await ask(`${path}/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
      await gone(`${id} is deleted`);
    }, keys.filter(key => key.project === id)) }, 'Delete'));

  const key = ({ id, name, project, by, made, ends, last, minutes, used }) => h('li', {},
    h('p', {}, h('b', {}, name), ' may test ', h('b', {}, project), '. It stops working on ', h('b', {}, date(ends)), '.'),
    h('small', {}, `${last === undefined ? 'Never used' : `Last used ${day(last)}, ${hour(last)}`}. Made by ${by}, ${date(made)}.${minutes === undefined ? '' : ` ${used} of ${minutes} minutes used this month.`}`),
    // Members end their own keys. If another person has the same name, the server still refuses it.
    (isOwner || by === me.name) && h('button', { class: 'link', 'aria-label': `Withdraw ${name}`, onclick: () => sure(`Withdraw ${name}?`, 'It stops working at once, wherever it is used.', 'Withdraw', async () => {
      await ask(`${path}/keys/${encodeURIComponent(id)}`, { method: 'DELETE' });
      await gone(`${name} does not work any more`);
    }) }, 'Withdraw'));

  /** Sends a form, and says below it what is wrong. */
  function form(send, ...parts) {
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

  const newProject = form(async given => {
    const { id } = await ask(`${path}/projects`, { method: 'POST', body: { id: given.get('id') } });
    await redraw();
    choice.value = id;
    $('input[name=id]').value = '';
    say(`${id} is made`);
  }, h('p', {}, 'A new project called ', h('input', { name: 'id', required: true, size: 14, pattern: '[a-z0-9]([a-z0-9\\-]{0,37}[a-z0-9])?', title: 'At most 39 small letters, digits and -, with no - at the start or the end', autocomplete: 'off', autocapitalize: 'none', spellcheck: 'false', 'aria-label': 'The name of the project' }), '.'),
  h('button', { class: 'button' }, 'Make the project'));

  const newKey = h('div', {}, form(async given => {
    // It works until the end of that day.
    const ends = new Date(`${given.get('ends')}T23:59:59`).getTime();
    const { key, name } = await ask(`${path}/keys`, { method: 'POST', body: { name: given.get('name'), project: given.get('project'), ends } });
    made.replaceChildren(h('p', { tabindex: -1 }, 'This is the key ', h('b', {}, name), '. Copy it now, it is shown once.'), h('div', { class: 'plainly' }, command(key)),
      h('p', { class: 'soft' }, 'Keep it with the secrets of the place that uses it, never in a file of your project.'));
    made.hidden = false;
    $('input[name=name]').value = '';
    await redraw();
    $('p', made).focus();
  }, h('p', {}, 'A new key called ', h('input', { name: 'name', required: true, maxlength: 60, size: 12, autocomplete: 'off', 'aria-label': 'The name of the key' }), ' may test ', choice,
    '. It stops working on ', h('input', { name: 'ends', type: 'date', required: true, min: field(1), value: field(90), 'aria-label': 'Its last day' }), '.'),
  h('button', { class: 'button' }, 'Make the key')));
  const first = h('p', { class: 'soft' }, 'A key is for one project. Make a project first.');

  function draw(projects, keys) {
    title.textContent = `${count(projects.length, 'project')}${isMember ? `, ${count(keys.length, 'key')}` : ''}`;
    list.replaceChildren(...projects.map(one => project(one, keys)));
    keyList.replaceChildren(...keys.map(key));
    const chosen = choice.value;
    choice.replaceChildren(...projects.map(({ id }) => h('option', {}, id)));
    if (projects.some(({ id }) => id === chosen)) choice.value = chosen;
    newKey.hidden = !projects.length;
    first.hidden = projects.length > 0;
  }

  draw(...await load());
  show('Projects and keys', header(me, account, 'keys'), h('main', { id: 'main', class: 'wide' }, h('section', { class: 'lead' }, title),
    h('section', { class: 'chapter' }, h('h2', {}, 'Projects'), list, isMember ? newProject : h('p', { class: 'soft' }, 'Members of the team make projects, and keys for them.'), isMember && !isOwner && h('p', { class: 'soft hint' }, 'Only an owner can delete a project, or withdraw the keys of others.')),
    isMember && h('section', { class: 'chapter' }, h('h2', {}, 'Keys'), h('p', { class: 'soft intro' }, 'For what cannot sign in, such as a CI system or an agent on a server. A key opens nothing but the runs of its project. It also stops when whoever made it leaves the team.'),
      keyList, first, newKey, made)));
}
