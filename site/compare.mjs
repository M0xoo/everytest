// The Compare page: its numbers come from bench/board.json. src/compare.json says which of them it shows, in which words, and has the few that are not on the board.
import { axis, ending, hidden, label, pace } from './src/race.js';

const NEEDED = ['id', 'place', 'tests', 'about', 'tool', 'versions.tool', 'versions.everytest', 'commit', 'machine', 'date', 'run', 'command', 'same',
  'total.tool.median', 'total.tool.rounds', 'total.everytest.median', 'total.everytest.rounds'];
const fromBoard = (row, board) => {
  if (!row.board) return row;
  const found = board.results.find(({ id }) => id === row.board);
  if (!found) throw new Error(`compare.json: bench/board.json has no "${row.board}"`);
  return { ...found, ...row };
};
/** One that only ran with a shared browser has no time for the default. */
const isSharedOnly = row => !row.total.everytest;
const shared = row => row.shared?.effect && row.shared.orders && row.shared.same[0] === row.shared.same[1] ? row.shared.everytest : undefined;
const at = (row, path) => path.split('.').reduce((value, name) => value?.[name], row);
/** What a result lacks to be shown. `app` and `effect` may be null, for what nobody has measured or checked, but have to be there. */
export const lacks = row => [...NEEDED.filter(path => !(isSharedOnly(row) && path.startsWith('total.everytest'))).filter(path => at(row, path) === undefined || at(row, path) === null), ...['app', 'effect'].filter(name => row[name] === undefined)];

const day = date => new Date(`${date}T00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const none = '<span class="none">not measured yet</span>';

/** Both sides of a result as they are shown: rounded once, so that what a reader subtracts is what we write. */
function sides(row) {
  const digits = row.total.tool.median < 100 ? 2 : 1, round = value => Math.round(value * 10 ** digits) / 10 ** digits, app = row.app === null ? 0 : round(row.app);
  const side = (name, total) => ({ name, total: round(total.median), app, own: round(round(total.median) - app), text: value => `${value.toFixed(digits)} s`, us: name === 'EveryTest' });
  const both = [side('EveryTest', row.total.everytest), side(row.tool, row.total.tool)].sort((a, b) => a.total - b.total);
  return { digits, app, first: both[0], last: both[1], ahead: round(both[1].total - both[0].total) };
}
const why = row => row.same[0] !== row.same[1] ? 'Results differ, does not count' : row.effect === false ? 'Effects differ, does not count' : '';

/** A win needs five rounds, and a check from outside that both tools did the same to the app. A loss is one without them. */
function verdict(row) {
  if (isSharedOnly(row)) return { text: '' };
  if (why(row)) return { text: why(row) };
  const { first, last } = sides(row), { tool, everytest } = row.total, within = (one, other) => one.median >= other.low && one.median <= other.high;
  if (first.total === last.total || within(tool, everytest) || within(everytest, tool)) return { text: 'Both took about the same time' };
  const open = first.us ? [...row.effect ? [] : ['effect not checked'], ...Math.min(tool.rounds, everytest.rounds) < 5 ? ['too few rounds'] : []] : [];
  if (open.length) return { text: `No winner yet: ${open.join(', ')}` };
  return { text: `${first.name} was done ${first.text(sides(row).ahead)} earlier`, won: true };
}
/** What the published page shows: a checked effect and five rounds, or a loss. */
const isProven = row => isSharedOnly(row) ? !why(row) && row.effect && Math.min(row.total.tool.rounds, shared(row)?.rounds ?? 0) >= 5 : !why(row) && row.effect && Math.min(row.total.tool.rounds, row.total.everytest.rounds) >= 5 || verdict(row).won && !sides(row).first.us;
const slug = name => name.toLowerCase().replace(/[^a-z0-9]+/g, '-'), tag = name => ` data-tool="${slug(name)}"`;
function bars(row) {
  if (why(row)) return '';
  const { app, first, last } = sides(row), wide = value => `calc(${(value / last.total).toFixed(4)} * (100% - var(--room)))`;
  return `<div class="duo">${[first, last].map(side => `<p${side.us ? ' class="us"' : ''}>${app ? `<i class="app" style="width:${wide(app)}"></i>` : ''}<i style="width:${wide(side.own)}"></i><span><b>${side.text(side.own)}</b> ${side.name}<small>${app ? `of ${side.text(side.total)} in total` : row.scope ?? 'in total'}</small></span></p>`).join('')}</div>`;
}
const said = row => `<p class="verdict${verdict(row).won ? ' yes' : ''}">${verdict(row).text}</p>`;
const item = (row, extra = '') => `<li${tag(row.tool)}><div><h3>${row.tests}</h3><p>${row.about}</p></div><div>${bars(row)}</div><div>${said(row)}<p>${row.same[0]} of ${row.same[1]} ${row.same[1] === 1 ? 'result' : 'results'} the same in both.${extra}</p></div></li>`;
const planted = row => row.planted ? ` We broke ${row.planted[1]} tests on purpose, and both noticed ${row.planted[0] === row.planted[1] ? 'each' : row.planted[0]}.` : ' We have not yet checked that both notice a broken test.';

const rounds = row => [row.total.tool.rounds, row.total.everytest.rounds].every(n => n === 1) ? 'one round' : `median of ${row.total.tool.rounds} rounds`;
/** The tools of one race: the same tests on the same machine, in the same run. Another run is another race. */
function raced(rows) {
  const same = row => JSON.stringify([row.race, row.tests, row.machine, row.run, row.commit, row.app, row.total.everytest]);
  const groups = [...Map.groupBy(rows, same).values()];
  return groups.map(rows => {
    const [{ id, race }] = rows, title = groups.filter(group => group[0].race === race).length > 1 ? `${race}, with ${rows.map(row => row.tool).join(', ')}` : race;
    const digits = Math.min(...rows.map(row => sides(row).digits)), round = value => Math.round(value * 10 ** digits) / 10 ** digits;
    const parts = (row, us) => row.parts?.map(([test, tool, ours]) => [test, us ? ours : tool]);
    return { id, title, rows, digits, app: round(rows[0].app ?? 0), lanes: [
      { name: 'EveryTest', total: round(rows[0].total.everytest.median), us: true, parts: parts(rows[0], true) },
      ...rows.map(row => ({ name: row.tool, total: round(row.total.tool.median), settled: !!verdict(row).won, parts: parts(row) }))] };
  });
}
function lane(side, { app, digits, lanes }) {
  const text = value => `${value.toFixed(digits)} s`, sum = side.parts?.reduce((all, [, seconds]) => all + seconds, 0), full = Math.max(...lanes.map(side => side.total));
  const blocks = app ? [['The app', app, 'app'], [side.name, side.total - app]] : side.parts ? [['Starting and ending', side.total - sum, 'rest'], ...side.parts] : [[side.name, side.total]];
  return `<div class="lane${side.us ? ' us' : ''}"${side.us ? '' : tag(side.name)} data-name="${side.name}" data-total="${side.total}"${side.settled ? ' data-settled' : ''}><div class="who"><b>${side.name}</b><span class="clock">${text(side.total - app)}</span><span class="of">${app ? `of ${text(side.total)} in total` : 'in total'}</span></div><div class="track">${blocks.map(([name, seconds, kind]) => `<i${kind ? ` class="${kind}"` : ''} style="--s:${+seconds.toFixed(3)}" title="${name}: ${text(seconds)}"></i>`).join('')}<em${side.total / full > .6 ? ' class="in"' : ''} style="--t:${side.total}">${label(side, lanes, digits)}</em></div></div>`;
}
function panel(race, isShown) {
  const { id, title, rows, lanes, digits } = race, [{ about, parts }] = rows, full = Math.max(...lanes.map(side => side.total));
  return `<div class="lanes" data-race="${id}" data-title="${title}" data-app="${race.app}" data-digits="${digits}" style="--full:${full}"${isShown ? '' : ' hidden'}>
<h3 class="sr">${title}: ${ending(lanes, digits)}</h3>${lanes.map(side => lane(side, race)).join('')}
<div class="axis" aria-hidden="true">${axis(full)}</div>
<p class="about"><span class="pace">${pace(full)}</span> ${about}. ${parts && !race.app ? 'Each block is one test, the pale one is starting and ending. ' : ''}${rows.map(row => `<span${tag(row.tool)}>${row.tool} ${row.versions.tool}: ${rounds(row)}, ${day(row.date)}.${verdict(row).won ? '' : ` ${verdict(row).text}.`} </span>`).join('')}<a href="#how">How we measured</a></p></div>`;
}

const spread = total => total.low === undefined ? '' : `${total.low.toFixed(2)} to ${total.high.toFixed(2)} s`;
const line = (row, machines, github) => {
  const other = row.total.tool, ours = row.total.everytest, together = shared(row), digits = other.median < 100 ? 2 : 1, app = row.app ?? 0;
  const cell = (total, words = '') => total ? `<b>${(Math.round(total.median * 10 ** digits) / 10 ** digits - Math.round(app * 10 ** digits) / 10 ** digits).toFixed(digits)} s</b>${app ? ` of ${total.median.toFixed(digits)} s` : ''}<small>${[words, spread(total)].filter(Boolean).join(', ')}</small>` : '–';
  return `<tr><th scope="row">${row.tests}<small>${row.same.join(' of ')} the same${row.effect ? ', and the same effect' : ', effect not checked'}${row.scope ? `. As each tool reports it, ${row.scope}` : ''}</small></th><td data-is="Other tool"><span>${cell(other, `${row.tool} ${row.versions.tool}`)}${row.how ? `<small>${row.how}</small>` : ''}</span></td><td data-is="EveryTest"><span>${cell(ours)}</span></td><td data-is="Shared browser"><span>${cell(together)}</span></td><td data-is="The app"><span>${app ? `${app.toFixed(digits)} s` : 'not split'}</span></td><td data-is="Rounds"><span>${other.rounds}</span></td><td data-is="Where"><span>${day(row.date)}<small>${machines[row.machine]}</small></span></td><td data-is="Report"><span><a href="${github}/actions/runs/${row.run}">The run</a><small>EveryTest at <code>${row.commit}</code></small></span></td></tr>
<tr class="ran"><td colspan="8"><code>${row.command}</code></td></tr>`;
};

export function compare(data, board, template, github) {
  const all = data.results.map(row => fromBoard(row, board)), machines = { ...board.machines, ...data.machines };
  const results = all.filter(row => {
    const missing = lacks(row);
    if (missing.length) console.log(`compare.json: "${row.id}" is not shown, it lacks ${missing.join(', ')}`);
    else if (!data.draft && !isProven(row)) console.log(`compare.json: "${row.id}" is not shown, its numbers prove nothing`);
    return !missing.length && (data.draft || isProven(row));
  });
  const placed = place => results.filter(row => row.place === place), races = raced(results.filter(row => row.race && !why(row)));
  if (!races.length) throw new Error('compare.json: no race has everything it needs');
  const open = results.some(row => row.app === null), kinds = [...new Set(placed('kinds').map(row => row.kind))];
  const cell = (kind, mode) => placed('kinds').filter(row => row.kind === kind && row.mode === mode).map(row => `<div${tag(row.tool)}>${bars(row)}${said(row)}${shared(row) && row.mode !== 'failure' ? `<p class="verdict">With a shared browser: ${sides(row).first.text(shared(row).median)}${row.app === null ? '' : ' in total'}</p>` : ''}</div>`).join('') + none;
  // The tools to choose from: those with a result on the page, then those that still wait for one.
  const has = name => results.some(row => row.tool === name), names = new Set([...results.map(row => row.tool), ...all.map(row => row.tool), ...data.missing.map(([name]) => name)]);
  const tools = [...names].map(name => {
    const own = results.filter(row => row.tool === name);
    return { name, results: own.length, losses: own.filter(row => verdict(row).won && !sides(row).first.us).length };
  });
  const waiting = [...data.missing.filter(([name]) => !has(name)), ...tools.filter(tool => !tool.results && !data.missing.some(([name]) => name === tool.name)).map(tool => [tool.name, 'no checked result yet'])];
  const pieces = {
    headline: ending(races[0].lanes, races[0].digits),
    open: ending([]),
    choose: tools.map(({ name, results, losses }) => `<button type="button" aria-pressed="${!!results}" data-choose="${slug(name)}" data-name="${name}" data-results="${results}" data-losses="${losses}"${results ? '' : ' class="waits"'}>${name}${results ? '' : '<span class="sr">, not measured yet</span>'}</button>`).join(''),
    hidden: hidden(tools.filter(tool => !tool.results)),
    races: races.map((race, i) => `<button type="button" aria-pressed="${!i}" data-pick="${race.id}">${race.title}</button>`).join(''),
    panels: races.map((race, i) => panel(race, !i)).join('\n'),
    split: results.some(row => row.app !== null) ? `<section id="split"><div class="wrap head"><h2>The app’s time is not the tool’s time</h2><p>The app’s own time comes from the browser’s own record of when the page was loading and working, read the same way for both tools. For Electron it is what starting and ending the app takes without a tool. We take it off the total, and the rest is the tool’s time.${open ? ' Where the two are not split, we show the total and say so.' : ''}</p></div></section>` : '',
    kinds: kinds.map(kind => `<tr data-holds><th scope="row"><b>${kind}</b><small>${placed('kinds').find(row => row.kind === kind).about}</small></th>${[['first', 'First run'], ['next', 'Next runs'], ['failure', 'After a failure']].map(([mode, name]) => `<td data-is="${name}">${cell(kind, mode)}</td>`).join('')}</tr>`).join('\n'),
    projects: placed('projects').map(row => item(row, planted(row))).join('\n'),
    close: placed('close').map(row => item(row)).join('\n'),
    missing: waiting.map(([name, why]) => `<li><b>${name}</b><span>${why}</span></li>`).join(''),
    read: day(data.runs.read),
    tools: data.runs.tools.map((name, i) => `<th scope="col"${i ? tag(name) : ' class="us"'}>${name}</th>`).join(''),
    runs: data.runs.rows.map(([name, ...cells]) => `<tr><th scope="row">${name}</th>${cells.map((value, i) => `<td data-is="${data.runs.tools[i]}" class="${value}${i ? '' : ' us'}"${i ? tag(data.runs.tools[i]) : ''}>${value}</td>`).join('')}</tr>`).join('\n'),
    results: tools.filter(tool => tool.results).map(({ name, results: count }) => `<details${tag(name)}><summary>Against ${name}<small>${count} ${count === 1 ? 'result' : 'results'}</small></summary><table class="every"><thead><tr>${['Tests', name, 'EveryTest', 'EveryTest, shared browser', 'The app’s own time', 'Rounds', 'When and where', 'Report'].map(title => `<th scope="col">${title}</th>`).join('')}</tr></thead><tbody>
${results.filter(row => row.tool === name).map(row => line(row, machines, github)).join('\n')}
</tbody></table></details>`).join('\n'),
  };
  const isEmpty = id => id === 'missing' ? !waiting.length : ['kinds', 'projects', 'close'].includes(id) && !placed(id).length;
  return template.replace(/<section id="(\w+)"[^>]*>[\s\S]*?<\/section>\s*/g, (section, id) => isEmpty(id) ? '' : section).replace(/\{\{(\w+)\}\}/g, (whole, name) => pieces[name] ?? whole);
}
