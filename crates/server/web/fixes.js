// What to fix, and the runs of an account.
import { $, $$, ask, command, copy, date, day, h, header, hour, icon, long, marked, say, show, who } from './page.js';
import { failure } from './words.js';

export const count = (number, one, many = `${one}s`) => `${number} ${number === 1 ? one : many}`;
export const picture = (run, file) => `/v1/runs/${encodeURIComponent(run)}/pictures/${encodeURIComponent(file)}`;

const at = fix => `/runs/${encodeURIComponent(fix.run)}?${new URLSearchParams({ test: fix.test })}`;

function forAgent(fix) {
  const place = `${fix.file}:${fix.line}`;
  const said = [`The test "${fix.titles.join(' › ')}" in ${place} fails.`, '', fix.error.trim()];
  if (fix.title) said.push('', `Step ${fix.step}: ${fix.title}`);
  if (fix.similar?.length) said.push('', `The closest: ${fix.similar.join(', ')}`);
  if (fix.tests > 1) said.push('', `${fix.tests} tests fail for this reason.`);
  said.push('', 'After your fix, run:', `everytest check ${place}`);
  return said.join('\n');
}

/** What stands in for a screen that nobody saw. */
function told(error) {
  const values = error.split('\n').filter(line => /^\s*(Expected|Received)\b.*:/.test(line));
  return (values.length ? values.map(line => line.trim()).join('\n') : error).trim();
}

function item(fix) {
  const reason = failure(fix);
  const shown = fix.picture
    ? h('img', { src: picture(fix.run, fix.picture), alt: 'The screen when the test failed', loading: 'lazy' })
    : h('pre', {}, fix.text || told(fix.error));
  return h('li', { class: 'item' },
    // The same link as the sentence beside it.
    h('a', { class: 'shown', href: at(fix), tabindex: -1, 'aria-hidden': 'true' }, shown),
    h('div', {},
      h('h2', {}, h('a', { href: at(fix) }, marked(reason))),
      h('p', { class: 'facts' }, h('span', {}, fix.project), fix.branch && h('span', {}, fix.branch), h('span', {}, fix.titles.at(-1)), fix.tests > 1 && h('span', {}, `${fix.tests} tests stop here`),
        h('span', {}, `since ${day(fix.since)}, ${hour(fix.since)}`)),
      fix.again && h('p', { class: 'again' }, who(fix.again.by), ` has been running it again since ${hour(fix.again.since)}. `, h('a', { href: `/runs/${encodeURIComponent(fix.again.run)}` }, 'Watch'))),
    h('button', { class: 'button quiet', onclick: () => copy(forAgent(fix), 'Copied. Paste it to your agent.') }, icon('copy'), 'Copy for agent'));
}

function result({ state, tests, done, failed }) {
  if (state === 'running') return h('span', { class: 'result now' }, h('i', { class: 'pulse' }), tests ? `${done} of ${tests}` : 'starts');
  if (state === 'failed') return h('span', { class: 'result bad' }, icon('cross'), failed ? `${failed} ${failed === 1 ? 'fails' : 'fail'}` : 'failed');
  if (state === 'passed' && !tests) return h('span', { class: 'result' }, 'no test ran');
  if (state === 'passed') return h('span', { class: 'result' }, icon('tick'), `${done} pass`);
  return h('span', { class: 'result' }, { waiting: 'waits', stopped: 'stopped', refused: 'not started' }[state]);
}

const row = run =>
  h('li', {}, h('a', { href: `/runs/${encodeURIComponent(run.id)}` },
    h('span', { class: 'number' }, run.number), result(run), h('span', { class: 'project' }, run.project, ' ', h('small', {}, run.branch)),
    who(run.by), h('time', {}, hour(run.started)), h('span', { class: 'length' }, run.duration === undefined ? '' : long(run.duration))));

/** Runs under the day they began on. Give it more, and it goes on from the last day. */
function days(level) {
  const all = h('div', { class: 'days' });
  let last;
  return {
    all,
    add(runs) {
      for (const run of runs) {
        const name = day(run.started);
        if (name !== last) all.append(h(level, {}, `Runs ${/^\d|day /.test(name) ? 'on ' : ''}${name}`), h('ol', { class: 'runs' }));
        last = name;
        all.lastChild.append(row(run));
      }
    },
  };
}

function minutes({ used, of }) {
  if (of === undefined) return null;
  const now = new Date();
  const renews = Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + 1, 1);
  return h('section', {}, h('h3', {}, 'This month'), h('p', {}, h('b', {}, used), ` of ${of} minutes used`),
    h('div', { class: 'bar', role: 'img', 'aria-label': `${used} of ${of} minutes` }, h('i', { style: { width: `${Math.min(100, (used / of) * 100)}%` } })),
    h('p', { class: 'soft' }, `Runs on machines of this server use them. They start again on ${date(renews)}.`));
}

/** The way to a first run. What is done already has a tick. */
async function first(me, account) {
  const isMember = account.role !== 'viewer';
  const [projects, keys] = isMember ? await Promise.all([ask(`/accounts/${account.id}/projects`), ask(`/accounts/${account.id}/keys`)]) : [[], []];
  const step = (number, isDone, title, ...more) =>
    h('li', {}, h('span', {}, isDone ? icon('tick') : number), h('div', {}, h('h2', {}, title, isDone && h('small', {}, ' done')), more));
  const make = h('a', { class: 'button quiet', href: `/${account.id}/keys` }, projects.length ? 'Make a key' : 'Make a project');
  return [
    h('section', { class: 'lead' }, h('h1', {}, 'Nothing has been sent yet'),
      h('p', {}, isMember ? `Hello ${me.name}. The first run appears here by itself.` : `A member of ${account.name} sends the first run. It appears here by itself.`)),
    isMember && h('ol', { class: 'todo' },
      step(1, projects.length > 0, 'Make a project', projects.length ? null : make),
      step(2, keys.length > 0, 'Make a key for it', projects.length && !keys.length ? make : null),
      step(3, false, 'Run your tests with the key', command(`EVERYTEST_SERVER=${location.origin} EVERYTEST_KEY=everytest_key_… everytest check`),
        h('p', {}, 'Run it in the folder with your EveryTest or Playwright tests, with your key in place of ', h('code', {}, 'everytest_key_…'), '.'),
        h('p', {}, 'In a CI system, make both variables of the job, the key as a secret. The command is then ', h('code', {}, 'everytest check'), '.'))),
  ];
}

/** Says when there is something new. What somebody reads stays where it is until they ask for it. */
function watch(account, newest) {
  const known = run => run && `${run.id} ${run.state}`;
  const looks = setInterval(async () => {
    if (document.hidden) return;
    const { runs } = await ask(`/accounts/${account.id}/runs?limit=1`).catch(() => ({ runs: [newest] }));
    if (known(runs[0]) === known(newest)) return;
    clearInterval(looks);
    if (!newest) return location.reload();
    $('main').prepend(h('p', { class: 'new', role: 'status' }, 'There is something new. ', h('button', { class: 'link', onclick: () => location.reload() }, 'Show it')));
  }, 5000);
}

function keys() {
  addEventListener('keydown', event => {
    if (event.metaKey || event.ctrlKey || event.altKey || event.target.closest('input, select, textarea')) return;
    const items = $$('.item');
    const now = items.findIndex(item => item.contains(document.activeElement));
    const move = { j: 1, k: -1 }[event.key];
    if (move) $('h2 a', items[Math.max(0, Math.min(items.length - 1, now + move))])?.focus();
    if (event.key === 'c') $('button', items[Math.max(0, now)])?.click();
  });
  return h('p', { class: 'keys' }, h('kbd', {}, 'J'), h('kbd', {}, 'K'), ' next and previous ', h('kbd', {}, 'C'), ' copy for your agent');
}

export async function fixes(server, me, account) {
  const [{ tests, failing, fixes, projects }, { runs, more }] = await Promise.all([
    ask(`/accounts/${account.id}/fixes`),
    ask(`/accounts/${account.id}/runs?limit=20`),
  ]);
  const top = header(me, account, 'fixes', fixes.length);
  watch(account, runs[0]);
  if (!runs.length && !fixes.length) return show('Nothing has been sent yet', top, h('main', { id: 'main', class: 'wide' }, await first(me, account)));

  const title = fixes.length ? `${count(fixes.length, 'thing')} to fix` : 'Nothing to fix';
  const newest = days('h3');
  newest.add(runs.filter(run => day(run.started) === day(runs[0]?.started)));
  const reasons = fixes.length === 1 ? (failing === 1 ? '' : ', for the same reason') : `, for ${fixes.length} reasons`;
  show(title, top, h('main', { id: 'main', class: 'wide' },
    h('section', { class: 'lead' }, h('h1', {}, title),
      h('p', {}, fixes.length ? `${failing} of ${count(tests, 'test')} ${failing === 1 ? 'fails' : 'fail'}${reasons}.` : `${tests === 1 ? 'The one test passes' : `All ${tests} tests pass`}.`)),
    fixes.length > 0 && h('ol', { class: 'items' }, fixes.map(item)),
    h('section', { class: 'foot' },
      h('div', {}, newest.all, (more || runs.length > $$('li', newest.all).length) && h('p', { class: 'note' }, h('a', { href: `/${account.id}/runs` }, 'All runs'))),
      h('aside', {},
        h('section', {}, h('h3', {}, 'Projects'), h('ul', { class: 'projects' }, projects.map(project =>
          h('li', {}, project.id, h('span', {}, project.failing ? `${project.failing} of ${project.tests} fail` : `${project.tests} pass`))))),
        minutes(account))),
    fixes.length > 0 && keys()));
}

export async function allRuns(server, me, account) {
  const list = days('h2');
  const load = async before => {
    const { runs, more } = await ask(`/accounts/${account.id}/runs?limit=50${before === undefined ? '' : `&before=${before}`}`);
    list.add(runs);
    earlier.hidden = !more;
    earlier.onclick = async () => {
      earlier.disabled = true;
      await load(runs.at(-1).started).catch(error => say(error.message));
      earlier.disabled = false;
    };
    return runs;
  };
  const earlier = h('button', { class: 'button quiet' }, 'Earlier runs');
  const [newest] = await load();
  watch(account, newest);
  if (!newest) return show('Nothing has been sent yet', header(me, account, 'runs'), h('main', { id: 'main', class: 'wide' }, await first(me, account)));
  show('Runs', header(me, account, 'runs'), h('main', { id: 'main', class: 'wide all' }, h('h1', {}, 'Runs'), list.all, earlier));
}
