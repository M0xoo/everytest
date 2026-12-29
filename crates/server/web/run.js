// A run, while it goes on and afterwards: what went when, and any test of it again.
import { $, $$, ask, command, copy, day, h, header, hour, icon, long, marked, sentence, show, who } from './page.js';
import { count } from './fixes.js';
import { follow, forAgent, name, place, reason, Recording } from './recording.js';
import { replay, ticks } from './replay.js';
import { failure } from './words.js';

const isBad = test => test.status === 'failed' || test.status === 'timedOut';
const SAID = { passed: 'passed', failed: 'failed', timedOut: 'took too long', skipped: 'skipped', running: 'goes on', waiting: 'waits' };

/** Two tests with the same reason are one thing to fix. */
function cause(test) {
  const { title, error, similar } = reason(test.tries.at(-1));
  return JSON.stringify([title, (title === undefined ? error : error.split('\n')[0]).replace(/\d+(\.\d+)?\s?m?s\b/g, ''), similar[0]]);
}

export async function run(server, me, id) {
  const path = `/runs/${encodeURIComponent(id)}`;
  let about = await ask(path);
  const account = me.accounts.find(account => account.id === about.account);
  const recording = new Recording();
  const asked = new URLSearchParams(location.search).get('test');
  let picked;
  let player;
  /** Makes the tests that still run longer, up to now. */
  let grow;

  const parts = Object.fromEntries(['top', 'timeline', 'one', 'rest'].map(part => [part, h('div', { class: 'part' })]));
  const drawn = {};
  /** Draws a part again if what it is made of is not the same any more, so nothing moves under a hand without a reason. */
  function part(name, made, make) {
    const key = JSON.stringify(made);
    if (drawn[name] === key) return;
    drawn[name] = key;
    parts[name].replaceChildren(...[make()].flat(3).filter(Boolean));
  }

  const isOn = () => about.state === 'running' || about.state === 'waiting';
  const one = () => picked?.tries.at(-1);

  function pick(test) {
    const isHere = parts.timeline.contains(document.activeElement);
    picked = test;
    history.replaceState(null, '', `${location.pathname}?${new URLSearchParams({ test: test.id })}`);
    draw();
    if (isHere) $('[aria-pressed=true]', parts.timeline)?.focus();
  }

  function headline() {
    const tests = recording.tests.size || about.tests;
    const failed = recording.failed.length;
    if (about.state === 'refused') return `Run ${about.number} did not start`;
    if (picked && isBad(picked)) return marked(failure(reason(one())));
    if (picked) return [h('mark', {}, `“${name(picked)}”`), ` ${SAID[picked.status]}`];
    if (about.state === 'waiting') return `Run ${about.number} waits for a machine`;
    if (about.state === 'running' && !tests) return `Run ${about.number} starts`;
    if (about.state === 'running') return [`${recording.done.length - failed} of ${tests} pass.`, h('br'), h('span', { class: 'soft' }, failed ? `${failed} failed so far.` : 'None failed so far.')];
    if (about.state === 'passed' && !tests) return `No test ran in run ${about.number}`;
    if (about.state === 'stopped') return `Run ${about.number} was stopped`;
    if (about.state === 'passed') return tests === 1 ? 'The one test passes' : `All ${tests} tests pass`;
    return `Run ${about.number} failed`;
  }

  function top() {
    const held = about.held?.find(held => held.test === picked?.id && held.until > Date.now());
    const again = picked && `everytest check ${place(picked)}`;
    const at = held && reason(one()).step;
    const from = at ? `step ${at}` : 'where it stopped';
    const dialog = held && h('dialog', { 'aria-labelledby': 'carry-on' }, h('h2', { id: 'carry-on' }, `Carry on from ${from}`),
      h('p', {}, 'Fix the test or the app on your computer, then run this. The steps before it are not done again. Once the test passes, it runs once more from the start.'),
      command(again), h('p', {}, `After ${hour(held.until)} it starts from the first step.`),
      h('form', { method: 'dialog' }, h('button', { class: 'button quiet' }, 'Close')));
    return [
      h('p', { class: 'crumb' }, account && (about.state === 'failed' ? h('a', { href: `/${account.id}` }, 'To fix') : h('a', { href: `/${account.id}/runs` }, 'Runs')), h('a', { href: location.pathname }, `Run ${about.number}`)),
      h('h1', {}, headline()),
      h('p', { class: 'facts' }, h('span', {}, about.project), about.branch && h('span', {}, about.branch), picked && isBad(picked) && h('span', {}, name(picked)),
        picked && h('code', {}, place(picked)), h('span', {}, who(about.by), `, ${day(about.started)}, ${hour(about.started)}`)),
      about.why && h('p', { class: 'reason' }, sentence(about.why)),
      about.state === 'waiting' && h('p', { class: 'reason' }, 'It starts by itself.'),
      about.state === 'stopped' && !about.why && h('p', { class: 'reason' }, 'It ended before all of its tests did, as when somebody ends the command.'),
      about.state === 'passed' && !recording.tests.size && !about.tests && h('p', { class: 'reason' }, 'Nothing was tested, so this says nothing about your app. Look at which files and names the command was given.'),
      recording.problem && h('p', { class: 'reason' }, recording.problem),
      (about.state === 'refused' || about.state === 'stopped') && [h('h2', {}, 'Go on with your own computer'), command('everytest check')],
      h('div', { class: 'row' },
        picked && isBad(picked) && h('button', { class: 'button', onclick: () => copy(forAgent(picked, one()), 'Copied. Paste it to your agent.') }, icon('copy'), 'Copy for agent'),
        held && h('button', { class: 'button quiet', onclick: () => dialog.showModal() }, `Carry on from ${from}`),
        held && h('span', { class: 'soft' }, icon('clock'), ` The machine waits at ${at ? `step ${at}` : 'the failure'} until ${hour(held.until)}.`)),
      dialog,
    ];
  }

  function timeline() {
    grow = undefined;
    const { length } = recording;
    const tries = [...recording.tests.values()].flatMap(test => test.tries.map((one, at) => ({ test, one, isLast: at === test.tries.length - 1 }))).sort((a, b) => a.one.at - b.one.at);
    if (!tries.length) return null;
    const workers = [...new Set(tries.map(({ one }) => one.worker))].sort((a, b) => a - b);
    const bars = [];
    const block = ({ test, one, isLast }) => {
      const goesOn = isLast && test.status === 'running';
      const said = isLast ? SAID[test.status] : 'failed, and ran again';
      const words = `${name(test)}, ${said}${goesOn ? '' : `, ${long(one.duration)}`}`;
      const bar = h('button', {
        class: [isLast && !isBad(test) ? goesOn && 'on' : 'bad'].filter(Boolean).join(' '), title: words, 'aria-label': words, 'aria-pressed': String(test === picked && isLast), 'data-test': test.id,
        tabindex: test === (picked ?? tries[0].test) && isLast ? 0 : -1, onclick: () => pick(test),
      });
      bars.push({ bar, one, goesOn });
      return bar;
    };
    const lanes = h('div', { class: 'lanes', onkeydown: event => {
      const move = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
      if (!move) return;
      event.preventDefault();
      event.stopPropagation();
      const at = tries.findIndex(({ test }) => test.id === event.target.dataset.test) + move;
      if (tries[at]) pick(tries[at].test);
    } }, workers.map((worker, at) => h('div', { class: 'lane', role: 'group', 'aria-label': `Worker ${at + 1}` }, tries.filter(({ one }) => one.worker === worker).map(block))));
    const now = one();
    const fan = now && now.duration > 0 && document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    const drawnFan = fan && document.createElementNS('http://www.w3.org/2000/svg', 'path');
    if (fan) {
      fan.setAttribute('viewBox', '0 0 100 10');
      fan.setAttribute('preserveAspectRatio', 'none');
      fan.setAttribute('class', 'fan');
      fan.setAttribute('aria-hidden', 'true');
      fan.append(drawnFan);
    }
    let scale;
    const place = length => {
      const next = ticks(length);
      scale?.replaceWith(next);
      scale = next;
      for (const { bar, one, goesOn } of bars) {
        bar.style.left = `${(one.at / length) * 100}%`;
        bar.style.width = `${((goesOn ? length - one.at : one.duration) / length) * 100}%`;
      }
      if (fan) drawnFan.setAttribute('d', `M${(now.at / length) * 100} 0H${((now.at + now.duration) / length) * 100}L100 10H0Z`);
    };
    const upTo = () => (isOn() ? Math.max(length, recording.now) : length);
    place(upTo());
    if (isOn()) grow = () => place(upTo());
    return h('section', { 'aria-label': 'Timeline' },
      h('div', { class: 'heading' }, h('h2', {}, isOn() ? `Run ${about.number} goes on` : `Run ${about.number} took ${long(length)}`),
        h('p', {}, picked ? [h('b', {}, name(picked)), ` ${SAID[picked.status]}${picked.tries.length > 1 ? `, try ${picked.tries.length}` : ''}`] : 'Press a test to see its steps.')),
      scale, lanes, fan);
  }

  function test() {
    player?.stop();
    player = undefined;
    const now = one();
    if (!now) return null;
    if (picked.status === 'running') return h('p', { class: 'soft note' }, 'You can replay this test when it ends.');
    player = replay(id, picked, now);
    return [
      h('div', { class: 'heading' }, h('h2', {}, `“${picked.titles.at(-1)}” took ${long(now.duration)}`), player.isFilm && h('p', {}, 'Drag the line to replay it.')),
      player.timeline, player.stage,
    ];
  }

  const link = test => h('a', { href: `?${new URLSearchParams({ test: test.id })}`, onclick: event => {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    pick(test);
    scrollTo({ top: 0 });
    $('h1').tabIndex = -1;
    $('h1').focus();
  } }, test.titles.at(-1));
  const others = (title, tests) => tests.length > 0 && [h('h3', {}, title),
    h('ul', { class: 'plain' }, tests.map(test => h('li', {}, icon('cross'), link(test), h('code', {}, place(test)))))];

  function rest() {
    const mine = picked && isBad(picked) ? cause(picked) : undefined;
    const failed = recording.failed.filter(test => test !== picked);
    const same = failed.filter(test => cause(test) === mine);
    const other = failed.filter(test => !same.includes(test));
    const passed = recording.done.filter(test => test.status === 'passed');
    const files = Map.groupBy(passed, test => test.file);
    const skipped = recording.done.filter(test => test.status === 'skipped').length;
    return h('section', { class: 'more' },
      h('div', {},
        others(`${same.length} more ${same.length === 1 ? 'test stops' : 'tests stop'} for the same reason`, same),
        others(mine ? `${count(other.length, 'test')} ${other.length === 1 ? 'fails' : 'fail'} for another reason` : `${count(other.length, 'test')} failed`, other),
        passed.length > 0 && h('h3', {}, `${count(passed.length, 'test')} ${passed.length === 1 ? 'passes' : 'pass'}`),
        [...files].map(([file, tests]) => h('details', { class: 'file' }, h('summary', {}, h('code', {}, file), h('span', {}, tests.length)),
          h('ul', {}, tests.map(test => h('li', {}, icon('tick'), link(test), h('em', {}, long(test.tries.at(-1).duration))))))),
        skipped > 0 && h('p', { class: 'soft note' }, `${count(skipped, 'test')} skipped.`)),
      mine && h('div', {}, h('h3', {}, 'What your agent gets'), h('pre', { class: 'agent', tabindex: 0 }, forAgent(picked, one()))));
  }

  function draw() {
    if (!picked && asked) picked = recording.tests.get(asked);
    if (!picked && !isOn()) picked = recording.failed[0];
    const progress = [about, recording.done.length, recording.failed.length, recording.problem, picked?.id, picked?.status];
    part('top', progress, top);
    part('timeline', [progress, recording.length, recording.tries], timeline);
    part('one', [picked?.id, picked?.status, picked?.tries.length], test);
    // Which files somebody opened stays as it is while tests go on.
    if (drawn.rest) for (const file of $$('details[open] summary code', parts.rest)) opened.add(file.textContent);
    part('rest', [progress, recording.done.length], rest);
    for (const file of $$('details', parts.rest)) file.open ||= opened.has($('code', file).textContent);
    hints.hidden = !player;
    document.title = `${picked ? picked.titles.at(-1) : `Run ${about.number}`} · EveryTest`;
  }
  const opened = new Set();
  const hints = h('p', { class: 'keys' },
    h('kbd', {}, 'Space'), ' replay ', h('kbd', {}, '←'), h('kbd', {}, '→'), ' steps, or tests while one in the bars is chosen ', h('kbd', {}, 'C'), ' copy for your agent');

  async function refresh() {
    about = await ask(path);
    draw();
  }

  show(`Run ${about.number}`, header(me, account), h('main', { id: 'main', class: 'wide run' }, Object.values(parts), hints));
  addEventListener('keydown', event => {
    if (event.metaKey || event.ctrlKey || event.altKey || $('dialog[open]')) return;
    if (event.target.closest('input, select, textarea') || (event.key === ' ' && event.target.closest('button, a, summary'))) return;
    if (event.key === 'c' && picked && isBad(picked)) copy(forAgent(picked, one()), 'Copied. Paste it to your agent.');
    if (!player || ![' ', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return;
    event.preventDefault();
    player.key(event.key);
  });
  draw();
  if (about.state === 'refused') return;
  setInterval(() => grow?.(), 250);

  // A run that waits has nothing to tell yet, and one that was stopped ends without a word.
  let later;
  const heard = () => { later ??= requestAnimationFrame(() => { later = undefined; draw(); }); };
  while (about.state === 'waiting') {
    await new Promise(done => setTimeout(done, 3000));
    await refresh().catch(() => {});
  }
  if (about.state === 'refused') return;
  await follow(`/v1${path}/events`, recording, heard, !isOn(), async () => {
    await refresh();
    return !isOn();
  });
}
