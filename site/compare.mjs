// The Compare page: every number on it comes from src/compare.json.
const NEEDED = ['id', 'place', 'tests', 'about', 'tool', 'versions.tool', 'versions.everytest', 'commit', 'machine', 'date', 'run', 'same',
  'total.tool.median', 'total.tool.rounds', 'total.everytest.median', 'total.everytest.rounds'];
const at = (row, path) => path.split('.').reduce((value, name) => value?.[name], row);
/** What a result lacks to be shown. `app` may be null, for a time nobody has measured, but has to be there. */
export const lacks = row => [...NEEDED.filter(path => at(row, path) === undefined || at(row, path) === null), ...row.app === undefined ? ['app'] : []];

const day = date => new Date(`${date}T00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const none = '<span class="none">not measured yet</span>';

/** Both sides of a result as they are shown: rounded once, so that what a reader subtracts is what we write. */
function sides(row) {
  const digits = row.total.tool.median < 3 ? 2 : 1, round = value => Math.round(value * 10 ** digits) / 10 ** digits, app = row.app === null ? 0 : round(row.app);
  const side = (name, total) => ({ name, total: round(total.median), app, own: round(round(total.median) - app), text: value => `${value.toFixed(digits)} s`, us: name === 'EveryTest' });
  const both = [side('EveryTest', row.total.everytest), side(row.tool, row.total.tool)].sort((a, b) => a.total - b.total);
  return { digits, app, first: both[0], last: both[1], ahead: round(both[1].total - both[0].total) };
}
const counts = row => row.same[0] === row.same[1];
/** Too few rounds name no winner. The own tests of a project take minutes, so three rounds do there. */
const settled = row => Math.min(row.total.tool.rounds, row.total.everytest.rounds) >= (row.place === 'projects' ? 3 : 5);

function verdict(row) {
  if (!settled(row)) return 'Too few rounds to name a winner';
  const { first, last } = sides(row);
  const { tool, everytest } = row.total, within = (one, other) => one.median >= other.low && one.median <= other.high;
  if (first.total === last.total || within(tool, everytest) || within(everytest, tool)) return 'Both took about the same time';
  const times = Math.floor(last.own / first.own * 10) / 10;
  return `${first.name} was ${times >= 1.2 ? `${times.toFixed(1).replace('.0', '')} times as fast` : 'a little faster'}`;
}
function bars(row) {
  const { app, first, last } = sides(row), wide = value => `calc(${(value / last.total).toFixed(4)} * (100% - var(--room)))`;
  return `<div class="duo">${[first, last].map(side => `<p${side.us ? ' class="us"' : ''}>${app ? `<i class="app" style="width:${wide(app)}"></i>` : ''}<i style="width:${wide(side.own)}"></i><span><b>${side.text(side.own)}</b> ${side.name}<small>${app ? `of ${side.text(side.total)} in total` : row.scope ?? 'in total'}</small></span></p>`).join('')}</div>`;
}
const item = (row, extra = '') => `<li><div><h3>${row.tests}</h3><p>${row.about}</p></div>${bars(row)}<div><p class="verdict${counts(row) ? ' yes' : ''}">${counts(row) ? verdict(row) : 'Does not count yet'}</p><p>${row.same[0]} of ${row.same[1]} ${row.same[1] === 1 ? 'result' : 'results'} the same in both.${extra}</p></div></li>`;
const planted = row => row.planted ? ` We broke ${row.planted[1]} tests on purpose, and both noticed ${row.planted[0] === row.planted[1] ? 'each' : row.planted[0]}.` : ' We have not yet checked that both notice a broken test.';

function lane(side, row, race) {
  const parts = row.parts?.map(([name, tool, us]) => [name, side.us ? us : tool]), sum = parts?.reduce((all, [, seconds]) => all + seconds, 0);
  const blocks = race.app ? [['The app', race.app, 'app'], [side.name, side.own]] : parts ? [['Starting and ending', side.total - sum, 'rest'], ...parts] : [[side.name, side.total]];
  return `<div class="lane${side.us ? ' us' : ''}" data-total="${side.total}"><div class="who"><b>${side.name}</b><span class="clock">${side.text(side.own)}</span><span class="of">${race.app ? `of ${side.text(side.total)} in total` : 'in total'}</span></div><div class="track">${blocks.map(([name, seconds, kind]) => `<i${kind ? ` class="${kind}"` : ''} style="--s:${+seconds.toFixed(3)}" title="${name}: ${side.text(seconds)}"></i>`).join('')}${side.total < race.last.total ? `<em${side.total / race.last.total > .6 ? ' class="in"' : ''} style="--t:${side.total}">${settled(row) ? `done, ${side.text(race.ahead)} ahead` : 'done'}</em>` : ''}</div></div>`;
}
const words = (row, race) => !settled(row) ? 'The same tests, on the same machine.' : race.ahead ? `${race.first.name} was done ${race.first.text(race.ahead)} before ${race.last.name}.` : `Both were done after ${race.first.text(race.first.total)}.`;
const rounds = row => [row.total.tool.rounds, row.total.everytest.rounds].every(n => n === 1) ? 'One round' : `Median of ${row.total.tool.rounds} rounds`;
function panel(row, shown) {
  const race = sides(row), step = [.25, .5, 1, 5, 10, 30, 60].find(size => race.last.total / size <= 8) ?? 120;
  const marks = Array.from({ length: Math.floor(race.last.total / step) + 1 }, (_, i) => i * step);
  const us = race.first.us ? race.first : race.last, tool = race.first.us ? race.last : race.first;
  return `<div class="lanes" data-race="${row.id}" data-app="${race.app}" data-digits="${race.digits}" data-end="${words(row, race)}"${settled(row) ? ' data-settled' : ''} style="--full:${race.last.total}"${shown ? '' : ' hidden'}>
<h3 class="sr">${row.race}: ${words(row, race)}</h3>${lane(us, row, race)}${lane(tool, row, race)}
<div class="axis" aria-hidden="true">${marks.map(mark => `<span style="left:${(mark / race.last.total * 100).toFixed(2)}%">${mark}${mark ? '' : ' s'}</span>`).join('')}</div>
<p class="about">${row.about}. ${row.parts && !race.app ? 'Each block is one test, the pale one is starting and ending. ' : ''}${rounds(row)}${settled(row) ? '' : ', too few to name a winner'}, ${day(row.date)}, ${row.tool} ${row.versions.tool}. <a href="#how">How we measured</a></p></div>`;
}

const spread = total => total.low === undefined ? '' : `${total.low} to ${total.high} s`;
const line = (row, machines, github) => {
  const { app, first, last } = sides(row), us = first.us ? first : last, tool = first.us ? last : first;
  const cell = (side, total) => `<b>${side.text(side.own)}</b>${app ? ` of ${side.text(side.total)}` : ''}<small>${side.us ? '' : `${side.name} ${row.versions.tool}`}${spread(total) ? `${side.us ? '' : ', '}${spread(total)}` : ''}</small>`;
  return `<tr><th scope="row">${row.tests}<small>${counts(row) ? `${row.same.join(' of ')} the same` : `${row.same.join(' of ')} the same, does not count yet`}${row.scope ? `. As each tool reports it, ${row.scope}` : ''}</small></th><td data-is="Other tool"><span>${cell(tool, row.total.tool)}</span></td><td data-is="EveryTest"><span>${cell(us, row.total.everytest)}</span></td><td data-is="App"><span>${app ? us.text(app) : 'not measured yet'}</span></td><td data-is="Rounds"><span>${row.total.tool.rounds === row.total.everytest.rounds ? row.total.tool.rounds : `${row.total.tool.rounds} and ${row.total.everytest.rounds}`}</span></td><td data-is="Where"><span>${day(row.date)}<small>${machines[row.machine]}</small></span></td><td data-is="Report"><span><a href="${github}/actions/runs/${row.run}">The run</a><small>EveryTest at <code>${row.commit}</code></small></span></td></tr>`;
};

export function compare(data, template, github) {
  const results = data.results.filter(row => {
    const missing = lacks(row);
    if (missing.length) console.log(`compare.json: "${row.id}" is not shown, it lacks ${missing.join(', ')}`);
    return !missing.length;
  });
  const placed = place => results.filter(row => row.place === place), races = results.filter(row => row.race);
  if (!races.length) throw new Error('compare.json: no race has everything it needs');
  const open = results.some(row => row.app === null), kinds = [...new Set(placed('kinds').map(row => row.kind))];
  const cell = (kind, mode) => { const row = placed('kinds').find(row => row.kind === kind && row.mode === mode); return row ? bars(row) : none; };
  const pieces = {
    headline: words(races[0], sides(races[0])),
    races: races.map((row, i) => `<button type="button" aria-pressed="${!i}" data-pick="${row.id}">${row.race}</button>`).join(''),
    panels: races.map((row, i) => panel(row, !i)).join('\n'),
    split: results.some(row => row.app !== null) ? `<section id="split"><div class="wrap head"><h2>The app’s time is not the tool’s time</h2><p>The app’s own time comes from the browser’s own record of when the page was loading and working, read the same way for both tools. We take it off the total, and the rest is the tool’s time.${open ? ' Where it is not measured yet, we show the total and say so.' : ''}</p></div></section>` : '',
    kinds: kinds.map(kind => `<tr><th scope="row"><b>${kind}</b><small>${placed('kinds').find(row => row.kind === kind).about}</small></th>${[['first', 'First run'], ['next', 'Next runs'], ['failure', 'After a failure']].map(([mode, name]) => `<td data-is="${name}">${cell(kind, mode)}</td>`).join('')}</tr>`).join('\n'),
    projects: placed('projects').map(row => item(row, planted(row))).join('\n'),
    close: placed('close').map(row => item(row)).join('\n'),
    missing: data.missing.map(([name, why]) => `<li><b>${name}</b><span>${why}</span></li>`).join(''),
    read: day(data.runs.read),
    tools: data.runs.tools.map((name, i) => `<th scope="col"${i ? '' : ' class="us"'}>${name}</th>`).join(''),
    runs: data.runs.rows.map(([name, ...cells]) => `<tr><th scope="row">${name}</th>${cells.map((value, i) => `<td class="${value}${i ? '' : ' us'}">${value}</td>`).join('')}</tr>`).join('\n'),
    results: results.map(row => line(row, data.machines, github)).join('\n'),
  };
  return template.replace(/\{\{(\w+)\}\}/g, (whole, name) => pieces[name] ?? whole);
}
