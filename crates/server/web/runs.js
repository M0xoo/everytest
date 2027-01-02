// The runs of an account, or of one of its projects, the newest first.
import { $, $$, ask, command, count, date, h, hour, icon, keepList, long, middle, NAME, panel, projectsOf, recount, say, show, side, when } from './page.js';

const LOOKS = 5000;

const STATES = { failed: ['cross', 'Failed'], passed: ['tick', 'Passed'], running: ['dot', 'Running'], waiting: ['clock', 'Waiting'], stopped: ['warn', 'Stopped'], refused: ['warn', 'Not started'] };
const isGoingOn = run => run.state === 'running' || run.state === 'waiting';
const isEmpty = run => run.state === 'passed' && !run.tests;
/** Whether somebody should look at it: also what never tested anything. */
const isBad = run => ['failed', 'stopped', 'refused'].includes(run.state) || isEmpty(run);
export const TRUNKS = ['main', 'master', 'trunk'];

/** The look of a state, and its name for those who do not see it. */
function state(run) {
  const [drawn, name] = isEmpty(run) ? ['warn', 'No test ran'] : STATES[run.state];
  return h('span', { class: 'state', role: 'img', 'aria-label': name, title: name }, drawn === 'dot' ? h('i', { class: 'dot' }) : icon(drawn));
}

/** What a run is called: what its commit says, unless there is more to say about the run. */
export function called(run) {
  // Only what it is about: the page of the run says all of it.
  const said = run.why && (/ minutes this month/.test(run.why) ? 'monthly limit reached' : run.why.split(/\. /)[0]);
  const why = said ? `: ${said}` : '';
  if (run.state === 'refused') return `Not started${why}`;
  if (run.state === 'stopped') return `Stopped${why}`;
  if (run.state === 'waiting') return /minutes|budget/.test(run.why) ? 'Waits for minutes' : 'Waits for a machine';
  if (isEmpty(run)) return 'No test ran';
  // GitHub makes such a commit to test a pull request, and nobody has written it.
  return run.message && !/^Merge [0-9a-f]{40} into [0-9a-f]{40}$/.test(run.message) ? run.message : `Run ${run.number}`;
}

function numbers({ state, tests, done, failed, skipped = 0 }) {
  const passed = done - failed - skipped;
  if (state === 'running') return [failed > 0 && h('b', {}, `${failed} failed`), h('span', {}, tests ? `${done} of ${tests} tests` : 'starts')];
  if (!done) return state !== 'waiting' && h('span', {}, 'no tests');
  return [failed > 0 && h('b', {}, `${failed} failed`), passed > 0 && h('span', {}, `${passed} passed`), skipped > 0 && h('span', {}, `${skipped} skipped`)];
}

function cells(run, isOfAll) {
  const name = called(run);
  const more = [name !== `Run ${run.number}` && `#${run.number}`, run.commit?.slice(0, 7)].filter(Boolean).join(' · ');
  return [state(run), h('span', { class: 'name' }, h('b', { title: name }, name), ' ', isOfAll && h('small', { class: 'of', title: run.project }, run.project), ' ', h('small', { class: 'which' }, more)),
    h('span', { class: 'branch', title: run.branch }, run.branch), h('span', { class: 'numbers' }, numbers(run)), h('span', { class: 'by', title: run.by.name }, run.by.name),
    h('span', { class: 'length' }, run.duration === undefined ? '' : long(run.duration)), h('time', { title: `${date(run.started)}, ${hour(run.started)}` }, when(run.started))];
}

/** The way to a first run: one command, and the key that it needs. */
function first(account, project, projects, keys) {
  const title = 'No runs yet';
  if (account.role === 'viewer') return middle('dash', title, h('p', {}, `A member of ${account.name} sends the first one.`));
  const steps = key => [
    h('p', {}, 'Install it, if this computer does not have it yet:'), command('curl -fsSL https://everytest.dev/install.sh | sh'),
    h('p', {}, 'Then run this in the folder with your tests:'), h('div', { class: 'sends' }, sends(key))];
  const sends = key => command(`EVERYTEST_SERVER=${location.origin} EVERYTEST_KEY=${key} everytest check`);
  const way = h('div', { class: 'way' });
  const wrong = h('p', { class: 'wrong', role: 'alert' });
  const known = project === undefined ? projects : [{ id: project }];
  const form = h('form', { onsubmit: async event => {
    event.preventDefault();
    const button = $('button', form);
    button.disabled = true;
    wrong.textContent = '';
    const id = form.elements.project.value;
    try {
      if (!known.length) await ask(`/accounts/${account.id}/projects`, { method: 'POST', body: { id } });
      const { key } = await ask(`/accounts/${account.id}/keys`, { method: 'POST', body: { name: 'first run', project: id } });
      way.replaceChildren(...steps(key),
        h('p', { class: 'last', tabindex: -1 }, 'The key is in the command, and is shown only now. The run appears here by itself.'));
      form.remove();
      asks.remove();
      $('.last', way).focus();
    } catch (error) {
      wrong.textContent = error.message;
      button.disabled = false;
    }
  } },
  h('label', {}, 'Project ', known.length ? h('select', { name: 'project', onchange: () => tell() }, known.map(({ id }) => h('option', {}, id))) : h('input', { name: 'project', size: 16, placeholder: 'shop-web', ...NAME })),
  h('button', { class: 'button' }, 'Make its key'));
  const asks = h('p', {});
  /** A key that was made before is not shown again, so the command has a gap for it. */
  function tell() {
    const has = keys.some(key => !key.reads && key.project === form.elements.project.value && key.ends > Date.now());
    asks.textContent = has ? 'This project has a key. Put it where the command says YOUR_KEY. If it is lost, make another.' : known.length ? 'A key lets your tests send their runs to a project.' : 'Name the project that your tests are of. Its key lets them send their runs.';
    $('button', form).textContent = has ? 'Make another key' : 'Make its key';
    way.replaceChildren(...(has ? steps('YOUR_KEY') : []));
  }
  tell();
  return middle('dash', title, asks, form, wrong, way);
}

export async function runs(server, me, account, projects) {
  const asked = new URLSearchParams(location.search).get('project') ?? undefined;
  const project = asked ?? (projects.length === 1 ? projects[0].id : undefined);
  const isOfAll = project === undefined;
  const title = project ?? (projects.length ? 'All runs' : 'Runs');
  const get = (limit, before) => ask(`/accounts/${account.id}/runs?${new URLSearchParams({ limit, ...(before !== undefined && { before }), ...(asked !== undefined && { project: asked }) })}`);
  const known = new Map();
  const list = h('ol', { class: 'runs' });
  const none = h('p', { class: 'none', role: 'status', hidden: true });
  const kept = new URLSearchParams(location.search);
  let isFailedOnly = kept.has('failed');
  let branch = kept.get('branch') ?? '';

  /** Rows that are there already change where they are, so that nothing moves under a hand. */
  function add(runs) {
    for (const run of runs) {
      const row = known.get(run.id) ?? { item: h('li', {}, h('a', { href: `/runs/${encodeURIComponent(run.id)}` })) };
      const is = JSON.stringify(run);
      if (row.is !== is) {
        const link = row.item.firstChild;
        link.className = `run ${isEmpty(run) ? 'empty' : run.state}`;
        link.replaceChildren(...cells(run, isOfAll));
      }
      if (!row.is) list.insertBefore(row.item, [...known.values()].filter(other => other.run.started < run.started).sort((a, b) => b.run.started - a.run.started)[0]?.item ?? null);
      known.set(run.id, Object.assign(row, { run, is }));
    }
    choose();
  }

  function sift() {
    const words = find.value.trim().toLowerCase().split(/\s+/);
    let shown = 0;
    for (const { run, item } of known.values()) {
      const text = [called(run), `#${run.number}`, run.commit, run.branch, run.by.name, run.project].join(' ').toLowerCase();
      item.hidden = (isFailedOnly && !isBad(run)) || (branch && run.branch !== branch) || !words.every(word => text.includes(word));
      shown += !item.hidden;
    }
    none.hidden = shown > 0;
    none.textContent = `None of the last ${count(known.size, 'run')} is like this.`;
    keepList(account, { project: asked, failed: isFailedOnly && 'yes', branch, find: find.value.trim() });
  }

  /** The branches of the runs that are here, the one that everybody shares first. */
  function choose(to = branch) {
    branch = to;
    const all = [...new Set([branch, ...[...known.values()].map(({ run }) => run.branch)].filter(Boolean))].sort((a, b) => TRUNKS.includes(b) - TRUNKS.includes(a) || a.localeCompare(b));
    branches.replaceChildren(h('option', { value: '' }, 'All branches'), ...all.map(name => h('option', {}, name)));
    branches.value = branch;
    sift();
  }

  const only = (name, isOn) => h('button', { 'aria-pressed': String(isFailedOnly === isOn), onclick: event => {
    isFailedOnly = isOn;
    for (const button of $$('button', event.currentTarget.parentElement)) button.setAttribute('aria-pressed', String(button === event.currentTarget));
    sift();
  } }, name);
  const branches = h('select', { 'aria-label': 'Branch', onchange: () => choose(branches.value) });
  const find = h('input', { type: 'search', placeholder: 'Find a run', 'aria-label': 'Find a run', value: kept.get('find'), oninput: sift });
  const tools = h('div', { class: 'tools' }, h('div', { class: 'choice', role: 'group', 'aria-label': 'Which runs' }, only('All', false), only('Failed', true)), branches, h('label', { class: 'find' }, icon('find'), find));
  const earlier = h('button', { class: 'button', onclick: async () => {
    earlier.disabled = true;
    await get(50, Math.min(...[...known.values()].map(({ run }) => run.started))).then(({ runs, more }) => { add(runs); earlier.hidden = !more; }).catch(error => say(error.message));
    earlier.disabled = false;
  } }, 'Earlier runs');

  const { runs: newest, more } = await get(50);
  const heading = h('h1', {}, title);
  const left = side(me, account, projects, 'runs', project ?? '');
  const look = async () => {
    if (document.hidden) return;
    const limit = [...known.values()].some(({ run }) => isGoingOn(run)) ? 20 : 1;
    let { runs } = await get(limit);
    if (!known.size) return runs.length && location.reload();
    if (limit === 1 && runs[0] && known.get(runs[0].id)?.is !== JSON.stringify(runs[0])) ({ runs } = await get(20));
    const hasEnded = runs.some(run => !isGoingOn(run) && known.get(run.id)?.is !== JSON.stringify(run));
    add(runs);
    if (hasEnded) recount(await projectsOf(account));
    for (const { run, item } of known.values()) $('time', item).textContent = when(run.started);
  };
  setInterval(() => look().catch(() => {}), LOOKS);
  if (!newest.length) {
    const keys = account.role === 'viewer' ? [] : await ask(`/accounts/${account.id}/keys`);
    return show(title, left, panel(h('h1', { class: 'again' }, title), first(account, project, projects, keys)));
  }

  earlier.hidden = !more;
  add(newest);
  const columns = h('div', { class: 'run columns', 'aria-hidden': 'true' }, h('span', {}), h('span', {}, 'Run'), h('span', {}, 'Branch'), h('span', {}, 'Tests'), h('span', { class: 'by' }, 'By'), h('span', { class: 'length' }, 'Time'), h('time', {}, 'When'));
  show(title, left, panel([heading, tools], h('div', { class: 'flat' }, columns, list, none, earlier)));
}
