// The projects of an account, and the keys for what cannot sign in.
import { $, ask, command, count, date, day, form, h, hour, NAME, number, panel, projectLinks, projectsOf, say, show, side, sure } from './page.js';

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
  const about = h('p', { class: 'soft hint' }, `Files that are kept make the next run on a machine start sooner. They stay for up to 7 days after their last use, and only runs of the same project can read them.${isOwner ? ' Turning it off deletes them.' : ''}`);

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

  /** Whether the files of a project wait for its next run on a machine. */
  const keeps = (id, isOn) => h('label', { class: 'keeps' }, h('input', { type: 'checkbox', checked: isOn, 'aria-label': `Keep the files of ${id}`, onchange: async event => {
    const box = event.target;
    box.disabled = true;
    try {
      await ask(`${path}/projects/${encodeURIComponent(id)}`, { method: 'PATCH', body: { keeps_files: box.checked } });
      say(box.checked ? `The files of ${id} are kept` : `The files of ${id} are not kept, and those that were are deleted`);
    } catch (error) {
      box.checked = !box.checked;
      say(error.message);
    }
    box.disabled = false;
    box.focus();
  } }), 'keep files');

  const project = ({ id, minutes, keeps_files: isKept }, keys) => h('li', {}, h('p', {}, h('b', {}, id), ' ', minutes !== undefined && h('small', {}, `${count(minutes, 'minute')} a month`)), isOwner ? keeps(id, isKept) : h('span', {}, isKept ? 'files are kept' : 'files are not kept'), h('span', {}, isMember && count(keys.filter(key => key.project === id).length, 'key')),
    isOwner && h('button', { class: 'link', 'aria-label': `Delete ${id}`, onclick: () => sure(`Delete ${id}?`, 'This cannot be taken back.', 'Delete', async () => {
      await ask(`${path}/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
      await gone(`${id} is deleted`);
    }, keys.filter(key => key.project === id)) }, 'Delete'));

  const key = ({ id, name, project, reads, by, made, ends, last, minutes, used }) => h('li', {},
    h('p', { title: `Made by ${by}, ${date(made)}` }, h('b', {}, name), ' ', h('small', {}, `${project}, ${reads ? 'only reads, ' : ''}by ${by}${minutes === undefined ? '' : `, ${number(used)} of ${number(minutes)} minutes`}`)),
    h('span', {}, last === undefined ? 'never used' : `used ${day(last)}, ${hour(last)}`), h('span', {}, `ends ${date(ends)}`),
    // Members end their own keys. If another person has the same name, the server still refuses it.
    (isOwner || by === me.name) && h('button', { class: 'link', 'aria-label': `Withdraw ${name}`, onclick: () => sure(`Withdraw ${name}?`, 'It stops working at once, wherever it is used.', 'Withdraw', async () => {
      await ask(`${path}/keys/${encodeURIComponent(id)}`, { method: 'DELETE' });
      await gone(`${name} does not work any more`);
    }) }, 'Withdraw'));

  const newProject = form(async given => {
    const { id } = await ask(`${path}/projects`, { method: 'POST', body: { id: given.get('id') } });
    // Before the list, as somebody may type the next one by then.
    $('input[name=id]').value = '';
    await redraw();
    choice.value = id;
    say(`${id} is made`);
  }, h('label', {}, 'New project', h('input', { name: 'id', size: 20, ...NAME })),
  h('button', { class: 'button' }, 'Make the project'));

  const newKey = h('div', {}, form(async given => {
    // It works until the end of that day.
    const ends = new Date(`${given.get('ends')}T23:59:59`).getTime();
    const { key, name } = await ask(`${path}/keys`, { method: 'POST', body: { name: given.get('name'), project: given.get('project'), reads: given.get('may') === 'read', ends } });
    made.replaceChildren(h('p', { tabindex: -1 }, 'This is the key ', h('b', {}, name), '. Copy it now, it is shown once.'), h('div', { class: 'plainly' }, command(key)),
      h('p', { class: 'soft' }, 'Keep it with the secrets of the place that uses it, never in a file of your project.'));
    made.hidden = false;
    $('input[name=name]').value = '';
    await redraw();
    $('p', made).focus();
  }, h('label', {}, 'New key', h('input', { name: 'name', required: true, maxlength: 60, size: 16, autocomplete: 'off' })), h('label', {}, 'Its project', choice),
    h('label', {}, 'It may', h('select', { name: 'may' }, h('option', { value: 'send' }, 'send and read runs'), h('option', { value: 'read' }, 'only read runs'))),
    h('label', {}, 'Last day', h('input', { name: 'ends', type: 'date', required: true, min: field(1), value: field(90) })),
  h('button', { class: 'button' }, 'Make the key')));
  const first = h('p', { class: 'soft' }, 'A key is for one project. Make a project first.');

  function draw(projects, keys) {
    title.textContent = `${count(projects.length, 'project')}${isMember ? `, ${count(keys.length, 'key')}` : ''}`;
    list.replaceChildren(...projects.map(one => project(one, keys)));
    about.hidden = !projects.length;
    keyList.replaceChildren(...keys.map(key));
    const chosen = choice.value;
    choice.replaceChildren(...projects.map(({ id }) => h('option', {}, id)));
    if (projects.some(({ id }) => id === chosen)) choice.value = chosen;
    newKey.hidden = !projects.length;
    first.hidden = projects.length > 0;
  }

  draw(...await load());
  show('Projects and keys', side(me, account, places, 'keys'), panel(title, h('div', { class: 'body' },
    h('section', { class: 'chapter' }, h('h2', {}, 'Projects'), list, about, isMember ? newProject : h('p', { class: 'soft' }, 'Members of the team make projects, and keys for them.'), isMember && !isOwner && h('p', { class: 'soft hint' }, 'Only an owner can delete a project, or withdraw the keys of others.')),
    isMember && h('section', { class: 'chapter' }, h('h2', {}, 'Keys'), keyList, first, newKey, made))));
}
