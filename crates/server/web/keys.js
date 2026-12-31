// The projects of an account, and the keys for what cannot sign in.
import { $, ask, command, count, date, day, h, hour, NAME, number, panel, projectLinks, projectsOf, say, show, side, sure } from './page.js';

/** What a field for a day wants, in the time of whoever looks. */
function field(days) {
  const day = new Date();
  day.setDate(day.getDate() + days);
  return [day.getFullYear(), day.getMonth() + 1, day.getDate()].map(part => String(part).padStart(2, '0')).join('-');
}

export async function keys(server, me, account, places) {
  const path = `/accounts/${account.id}`;
  const isMember = account.role !== 'viewer';
  const isOwner = account.role === 'owner';
  const title = h('h1', { tabindex: -1 });
  const list = h('ul', { class: 'table' });
  const keyList = h('ul', { class: 'table' });
  const made = h('div', { class: 'made', hidden: true });
  const choice = h('select', { name: 'project' });

  const load = () => Promise.all([ask(`${path}/projects`), isMember ? ask(`${path}/keys`) : []]);
  const redraw = async () => {
    draw(...await load());
    $('nav.projects').replaceWith(projectLinks(account, await projectsOf(account)));
  };
  async function gone(said) {
    made.hidden = true;
    await redraw();
    say(said);
  }

  const project = ({ id, minutes }, keys) => h('li', {}, h('p', {}, h('b', {}, id)), h('span', {}, minutes !== undefined && `${count(minutes, 'minute')} a month`), h('span', {}, isMember && count(keys.filter(key => key.project === id).length, 'key')),
    isOwner && h('button', { class: 'link', 'aria-label': `Delete ${id}`, onclick: () => sure(`Delete ${id}?`, 'This cannot be taken back.', 'Delete', async () => {
      await ask(`${path}/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
      await gone(`${id} is deleted`);
    }, keys.filter(key => key.project === id)) }, 'Delete'));

  const key = ({ id, name, project, by, made, ends, last, minutes, used }) => h('li', {},
    h('p', { title: `Made by ${by}, ${date(made)}` }, h('b', {}, name), ' ', h('small', {}, `${project}, by ${by}${minutes === undefined ? '' : `, ${number(used)} of ${number(minutes)} minutes`}`)),
    h('span', {}, last === undefined ? 'never used' : `used ${day(last)}, ${hour(last)}`), h('span', {}, `ends ${date(ends)}`),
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
  }, h('label', {}, 'New project', h('input', { name: 'id', size: 20, ...NAME })),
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
  }, h('label', {}, 'New key', h('input', { name: 'name', required: true, maxlength: 60, size: 16, autocomplete: 'off' })), h('label', {}, 'Its project', choice),
    h('label', {}, 'Last day', h('input', { name: 'ends', type: 'date', required: true, min: field(1), value: field(90) })),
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
  show('Projects and keys', side(me, account, places, 'keys'), panel(title, h('div', { class: 'body' },
    h('section', { class: 'chapter' }, h('h2', {}, 'Projects'), list, isMember ? newProject : h('p', { class: 'soft' }, 'Members of the team make projects, and keys for them.'), isMember && !isOwner && h('p', { class: 'soft hint' }, 'Only an owner can delete a project, or withdraw the keys of others.')),
    isMember && h('section', { class: 'chapter' }, h('h2', {}, 'Keys'), keyList, first, newKey, made))));
}
