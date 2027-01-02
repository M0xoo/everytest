// How each test of a project went in its last runs: what fails, always or now and then, and what is slow.
import { ask, count, date, h, long, middle, panel, show, side } from './page.js';
import { TRUNKS } from './runs.js';
import { failure } from './words.js';

/** So many are shown at first. */
const FIRST = 50;
const SLOWEST = 10;
/** From here on a test is slow. */
const SLOW = 1000;
/** So many runs say what a test takes now. */
const LATE = 5;

const median = times => times.toSorted((a, b) => a - b)[Math.floor(times.length / 2)];

/** What the runs say about a test, by the same rules as Studio. The newest run is the first. */
function told(test, runs) {
  const went = test.runs.flatMap((one, at) => (one && !['skipped', 'not-run'].includes(one.verdict) ? [{ ...one, run: runs[at] }] : []));
  const times = went.filter(one => one.verdict === 'passed' && one.duration !== undefined).map(one => one.duration);
  const before = times.length >= 2 * LATE ? median(times.slice(LATE)) : undefined;
  const now = times.length ? median(times.slice(0, LATE)) : undefined;
  const fails = went.findIndex(one => one.verdict !== 'failed');
  return {
    ...test, went, now,
    last: went.find(one => one.verdict !== 'passed'),
    /** How often it failed in a row until now. */
    row: fails < 0 ? went.length : fails,
    bad: went.filter(one => one.verdict !== 'passed').length,
    // A few milliseconds more say nothing.
    was: now >= before * 1.5 && now - before >= 200 ? before : undefined,
    away: test.runs.findIndex(one => one !== null),
  };
}

function said({ went, row, bad }) {
  if (row) return row < went.length ? `fails since run ${went[row - 1].run.number}` : row === 1 ? 'failed' : `failed in all ${row} runs`;
  if (went[0].verdict === 'aside') return 'fails, set aside';
  const again = went.filter(one => one.verdict === 'flaky').length;
  return again === bad ? `second try in ${again} of ${went.length}` : `failed in ${bad} of ${went.length}`;
}

const isAside = ({ went }) => went[0].verdict === 'aside';

export async function tests(server, me, account, projects) {
  const asked = new URLSearchParams(location.search);
  const project = asked.get('project') ?? projects[0]?.id;
  const left = side(me, account, projects, 'tests');
  const nothing = (title, text, ...parts) => middle('dash', title, h('p', {}, text), parts);
  if (project === undefined) {
    return show('Tests', left, panel(h('h1', { class: 'again' }, 'Tests'), nothing('No runs yet', 'Here you see which tests fail now and then, and which are slow.', h('a', { class: 'button', href: `/${account.id}` }, 'To the runs'))));
  }

  const given = new URLSearchParams({ project });
  const { runs: newest } = await ask(`/accounts/${account.id}/runs?${given}&limit=100`);
  const branches = [...new Set([asked.get('branch'), ...newest.map(run => run.branch)].filter(Boolean))].sort((a, b) => TRUNKS.includes(b) - TRUNKS.includes(a) || a.localeCompare(b));
  // What fails on the branch of somebody says little about the test.
  const branch = asked.get('branch') ?? branches.find(name => TRUNKS.includes(name)) ?? '';
  const { runs, tests } = await ask(`/accounts/${account.id}/tests?${given}${branch && `&${new URLSearchParams({ branch })}`}`);

  const choice = (name, now, options) => {
    const choose = h('select', { 'aria-label': name, title: now || 'All branches', onchange: () => location.assign(`/${account.id}/tests?${new URLSearchParams(name === 'Project' ? { project: choose.value } : { project, branch: choose.value })}`) }, options);
    return choose;
  };
  const bar = [h('h1', {}, 'Tests'), h('div', { class: 'tools' },
    choice('Project', project, projects.map(({ id }) => h('option', { selected: id === project }, id))),
    branches.length > 0 && choice('Branch', branch, [h('option', { value: '', selected: !branch }, 'All branches'), branches.map(name => h('option', { value: name, selected: name === branch }, name))]))];
  const page = (...parts) => show('Tests', left, panel(bar, ...parts));

  if (!newest.length) return page(nothing('No runs yet', `Once ${project} has runs, you see here which tests fail now and then, and which are slow.`, h('a', { class: 'button', href: `/${account.id}?${given}` }, 'To the first run')));
  if (!runs.length) return page(nothing('No finished run yet', `Once a run of ${branch || project} is over, you see here how each of its tests went.`, h('a', { class: 'button', href: `/${account.id}?${given}` }, 'To the runs')));

  const all = tests.map(test => told(test, runs)).filter(test => test.went.length);
  // What fails now, then what failed most often, and last what is known to fail.
  const bad = all.filter(test => test.bad).sort((a, b) => isAside(a) - isAside(b) || (b.row > 0) - (a.row > 0) || b.bad / b.went.length - a.bad / a.went.length);
  const slow = all.filter(test => test.now >= SLOW || test.was !== undefined).sort((a, b) => b.now - a.now).slice(0, SLOWEST);

  const name = ({ titles, file, line, project, away }, more) => h('span', { class: 'test' }, h('b', { title: titles.join(' › ') }, titles.at(-1)), ' ',
    h('small', {}, [`${file}:${line}`, project, away > 0 && `not in the last ${away === 1 ? 'run' : `${away} runs`}`].filter(Boolean).join(', ')), more);
  const row = (test, run, ...parts) => h('li', {}, h('a', { href: `/runs/${encodeURIComponent(run.id)}?${new URLSearchParams({ test: test.test })}`, title: `Run ${run.number}, ${date(run.started)}` }, parts));
  /** A mark for each run, the newest at the right: the higher, the worse. */
  const marks = test => h('span', { class: 'marks', 'aria-hidden': 'true' }, test.runs.map(one => h('i', { class: one?.verdict ?? 'not-run' })).reverse());
  const reason = said => h('small', { class: 'reason', title: said }, said);
  const badly = test => row(test, test.last.run, name(test, test.last.error !== undefined && reason(failure({ error: test.last.error }))),
    h('span', { class: test.row ? 'red' : 'soft' }, said(test)), marks(test));
  const slowly = test => row(test, (test.last ?? test.went[0]).run, name(test), h('span', { class: 'soft' }, test.was !== undefined && `slower, was ${long(test.was)}`), h('span', { class: 'took' }, long(test.now)));

  const list = h('ul', { class: 'went' }, bad.slice(0, FIRST).map(badly));
  const rest = bad.length > FIRST && h('button', { class: 'button', onclick: () => {
    rest.remove();
    list.append(...bad.slice(FIRST).map(badly));
    list.children[FIRST].firstChild.focus();
  } }, `Show all ${count(bad.length, 'test')}`);
  page(h('div', { class: 'body wide' },
    h('p', { class: 'soft chapter' }, `${runs.length === 1 ? 'The last finished run' : `The last ${runs.length} finished runs`} of ${branch || 'all branches'}, since ${date(runs.at(-1).started)}: ${count(all.length, 'test')}.`),
    h('section', { class: 'chapter' }, h('h2', {}, 'Fail, or pass only now and then'), bad.length ? list : h('p', { class: 'soft' }, runs.length === 1 ? 'No test failed in this run.' : 'No test failed in these runs.'), rest),
    h('section', { class: 'chapter' }, h('h2', {}, 'Slow'), slow.length ? h('ul', { class: 'went' }, slow.map(slowly)) : h('p', { class: 'soft' }, 'No test takes a second or longer.'))));
}
