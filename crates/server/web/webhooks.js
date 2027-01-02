// The addresses that hear of the runs of a project, and what became of each message. Only owners see them.
import { $, ask, command, count, date, day, doing, form, h, hour, icon, middle, panel, Refused, say, show, side, sure, when } from './page.js';

const LOOKS = 5000;
const SOON = 1000;

const EVENTS = { 'run.started': 'Run started', 'run.passed': 'Run passed', 'run.failed': 'Run failed', 'run.stopped': 'Run stopped', 'run.recovered': 'Passed again', 'test.flaky': 'Flaky tests' };
const SECOND = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', second: '2-digit' });

export async function webhooks(server, me, account, projects) {
  const asked = new URLSearchParams(location.search);
  const project = asked.get('project') ?? projects[0]?.id;
  const left = side(me, account, projects, 'webhooks');
  if (project === undefined) {
    return show('Webhooks', left, panel(h('h1', { class: 'again' }, 'Webhooks'), middle('dash', 'No projects yet', h('p', {}, 'A webhook tells a program of yours what happens in the runs of a project.'), h('a', { class: 'button', href: `/${account.id}/keys` }, 'Make a project'))));
  }
  const path = `/accounts/${account.id}/projects/${encodeURIComponent(project)}/webhooks`;
  const page = webhook => `/${account.id}/webhooks?${new URLSearchParams({ project, ...(webhook && { webhook }) })}`;
  const id = asked.get('webhook');
  const all = await ask(path);
  if (id === null) return list();
  const webhook = all.find(webhook => webhook.id === id);
  if (!webhook) throw new Refused(404, 'This webhook is not there any more.');
  return messages(webhook);

  function list() {
    const title = h('h1', { tabindex: -1 });
    const table = h('ul', { class: 'table' });
    const made = h('div', { class: 'made', hidden: true });
    const none = h('p', { class: 'soft' }, `No address hears of the runs of ${project} yet.`);

    const LAST = { sent: 'last one arrived', waiting: 'last one waits', failed: 'last one failed' };
    const row = ({ id, url, events, by, made: since, last }) => h('li', {},
      h('p', { title: `Made by ${by}, ${date(since)}` }, h('a', { class: 'address', title: url, href: page(id) }, h('b', {}, url)), ' ', h('small', {}, events.length === Object.keys(EVENTS).length ? 'everything' : events.map(event => EVENTS[event]).join(', '))),
      h('span', { class: last === 'failed' && 'red' }, LAST[last] ?? 'nothing sent yet'), h('span', {}, `since ${date(since)}`),
      h('button', { class: 'link', 'aria-label': `Remove ${url}`, onclick: () => sure('Remove this webhook?', `${url} hears nothing any more, also not what still waits.`, 'Remove', async () => {
        await ask(`${path}/${encodeURIComponent(id)}`, { method: 'DELETE' });
        made.hidden = true;
        draw(await ask(path));
        say('The webhook is removed');
      }) }, 'Remove'));

    function draw(all) {
      title.textContent = count(all.length, 'webhook');
      table.replaceChildren(...all.map(row));
      none.hidden = all.length > 0;
    }

    const choice = h('select', { 'aria-label': 'Project', title: project, onchange: () => location.assign(`/${account.id}/webhooks?${new URLSearchParams({ project: choice.value })}`) }, projects.map(({ id }) => h('option', { selected: id === project }, id)));
    const make = form(async given => {
      const { secret } = await ask(path, { method: 'POST', body: { url: given.get('url'), events: given.getAll('events') } });
      made.replaceChildren(h('p', { tabindex: -1 }, 'This is the secret of the webhook. Copy it now, it is shown once.'), h('div', { class: 'plainly' }, command(secret)),
        h('p', { class: 'soft' }, 'Messages are signed with it, so your program can tell that they come from here.'));
      made.hidden = false;
      $('input[name=url]').value = '';
      draw(await ask(path));
      $('p', made).focus();
    }, h('label', {}, 'New webhook', h('input', { name: 'url', type: 'url', required: true, maxlength: 2000, size: 44, placeholder: 'https://', autocomplete: 'off' })),
    h('fieldset', { class: 'events' }, h('legend', {}, 'What it hears'), Object.entries(EVENTS).map(([event, name]) => h('label', { title: event }, h('input', { type: 'checkbox', name: 'events', value: event, checked: true }), name))),
    h('button', { class: 'button' }, 'Make the webhook'));

    draw(all);
    show('Webhooks', left, panel([title, h('div', { class: 'tools' }, choice)], h('div', { class: 'body' },
      h('section', { class: 'chapter' }, table, none), h('section', { class: 'chapter' }, make, made))));
  }

  async function messages({ url, id }) {
    const get = after => ask(`${path}/${encodeURIComponent(id)}/deliveries${after ? `?${new URLSearchParams({ after })}` : ''}`);
    const known = new Map();
    const list = h('ol', { class: 'messages' });
    const none = h('p', { class: 'none' }, 'Nothing was sent yet. The next run is the first that it hears of.');
    let next;
    /** The last tries of the messages that somebody sent again here. */
    const again = new Map();
    let isSoon = false;
    let later;

    /** The server says when it tries the next time already while it sends, so `next` does not tell. */
    const isSending = ({ id, state, tries }) => state === 'waiting' && (!tries.length || again.get(id) === tries.at(-1).at);
    const at = time => `${day(time)}, ${SECOND.format(time)}`;
    function became(message) {
      const { state, next, tries } = message;
      if (state === 'sent') return 'arrived';
      if (state === 'failed') return `did not arrive, tried ${count(tries.length, 'time')}`;
      return !isSending(message) && next > Date.now() ? `tried ${count(tries.length, 'time')}, again ${day(next) === 'today' ? 'at' : 'tomorrow at'} ${hour(next)}` : 'is being sent';
    }
    const LOOK = { sent: ['tick', 'Arrived'], waiting: ['clock', 'Waiting'], failed: ['cross', 'Did not arrive'] };

    /** The line of a message, and what is below it once it is open. */
    function parts(message) {
      const { id: delivery, type, run, at: happened, state, next, tries, body } = message;
      const [drawn, name] = LOOK[state];
      return [
        h('summary', { class: state }, h('span', { class: 'state', role: 'img', 'aria-label': name }, icon(drawn)), h('b', { title: type }, EVENTS[type] ?? type),
          h('span', { class: 'of' }, body && `Run ${body.run.number}, ${body.run.branch}`), h('span', { class: 'became' }, became(message)), h('time', { title: `${date(happened)}, ${hour(happened)}` }, when(happened))),
        h('div', { class: 'sent' },
          h('dl', { class: 'facts' }, tries.map(({ at: time, status, error }) => [h('dt', {}, at(time)), h('dd', {}, status === undefined ? error : `answered ${status}`)]),
            !isSending(message) && next > Date.now() && [h('dt', {}, at(next)), h('dd', { class: 'soft' }, 'the next try')]),
          h('div', { class: 'row' }, h('button', { class: 'button', disabled: !body, onclick: doing(async () => {
            await ask(`${path}/${encodeURIComponent(id)}/deliveries/${encodeURIComponent(delivery)}/again`, { method: 'POST' });
            again.set(delivery, tries.at(-1)?.at);
            await look();
            wait();
            say('It is sent again');
          }) }, 'Send again'), h('a', { class: 'button', href: `/runs/${encodeURIComponent(run)}` }, 'To the run')),
          body ? h('pre', { tabindex: 0, 'aria-label': 'What was sent' }, JSON.stringify(body, null, 2)) : h('p', { class: 'soft' }, 'The run was removed, and with it what was sent.')),
      ];
    }

    function add(deliveries, isNewer) {
      const fresh = [];
      for (const message of deliveries) {
        const is = JSON.stringify(message);
        const before = known.get(message.id);
        // What is open stays open.
        if (before && before.is !== is) before.item.firstChild.replaceChildren(...parts(message));
        const item = before?.item ?? h('li', {}, h('details', {}, parts(message)));
        if (!before) fresh.push(item);
        known.set(message.id, { is, item });
      }
      list[isNewer ? 'prepend' : 'append'](...fresh);
      none.hidden = known.size > 0;
      earlier.hidden = !next;
    }

    const earlier = h('button', { class: 'button', onclick: doing(async () => {
      const page = await get(next);
      ({ next } = page);
      add(page.deliveries);
    }) }, 'Earlier messages');

    async function look() {
      const page = await get();
      // So much is new that something is missing between it and what is here.
      if (known.size && !page.deliveries.some(({ id }) => known.has(id))) {
        known.clear();
        list.replaceChildren();
      }
      if (!known.size) ({ next } = page);
      add(page.deliveries, true);
      isSoon = page.deliveries.some(isSending);
    }

    /** Looks again and again, sooner while a message is on its way. */
    function wait() {
      clearTimeout(later);
      later = setTimeout(async () => {
        if (!document.hidden) await look().catch(() => {});
        wait();
      }, isSoon ? SOON : LOOKS);
    }

    await look();
    wait();
    show('Messages of a webhook', left, panel([h('a', { class: 'back', href: page(), 'aria-label': 'Back to the webhooks' }, icon('left')), h('h1', { class: 'address', title: url }, url)], h('div', { class: 'flat' }, list, none, earlier)));
  }
}
