// The machines of the server: how much of them an account has used, and what one run gets.
import { ask, count, date, h, number, panel, show, side } from './page.js';

const size = bytes => (bytes < 1e6 ? `${Math.ceil(bytes / 1e3)} KB` : bytes < 1e9 ? `${(bytes / 1e6).toFixed(1)} MB` : bytes < 1e12 ? `${(bytes / 1e9).toFixed(1)} GB` : `${(bytes / 1e12).toFixed(1)} TB`);

export async function machines(server, me, account, projects) {
  const { used, of, renews, by, limits, stored } = await ask(`/accounts/${account.id}/usage`);
  const facts = Object.entries({
    'This month': of === undefined ? count(used, 'minute') : [`${number(used)} of ${number(of)} minutes`, h('div', { class: 'share', role: 'img', 'aria-label': `${number(used)} of ${number(of)} minutes` }, h('i', { style: { width: `${Math.min(100, (used / of) * 100)}%` } }))],
    ...(of !== undefined && { 'Starts again': date(renews) }),
    ...(limits && {
      'One run gets': `${count(limits.minutes, 'minute')}, ${count(limits.processors, 'processor')}, ${limits.memory} GB`,
      ...(limits.runs !== undefined && { 'At once': count(limits.runs, 'machine') }),
      'Runs are kept': count(limits.days, 'day'),
    }),
    'Runs take': size(stored),
  });
  show('Machines', side(me, account, projects, 'machines'), panel(h('h1', { class: 'again' }, 'Machines'), h('div', { class: 'body' },
    h('dl', { class: 'facts' }, facts.map(([name, said]) => [h('dt', {}, name), h('dd', {}, said)])),
    by.length > 0 && [h('h2', {}, 'Who used them'), h('ul', { class: 'table used' }, by.map(({ name, projects }) =>
      h('li', {}, h('p', {}, h('b', {}, name)), h('span', { class: 'rest-of' }, Object.entries(projects).map(([project, minutes]) => `${project} ${count(minutes, 'minute')}`).join(', ')))))])));
}
