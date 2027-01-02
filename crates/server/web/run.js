// A run, while it goes on and afterwards. It opens on the first test that failed.
import { $, $$, ask, command, count, date, h, hour, icon, listLeft, long, middle, PHONE, runsOf, sentence, show, sure, when } from './page.js';
import { cause, follow, name, place, reason, Recording } from './recording.js';
import { replay, ticks } from './replay.js';
import { called } from './runs.js';
import { failure } from './words.js';

const isBad = test => test.status === 'failed' || test.status === 'timedOut';
const SAID = { passed: 'passed', failed: 'failed', timedOut: 'took too long', skipped: 'skipped', running: 'running', waiting: 'waiting' };
const TIMES = 'times';
/** From so many tests on they can be searched, and those with one cause are folded. */
const MANY = 10;

export async function run(server, me, id) {
  const path = `/runs/${encodeURIComponent(id)}`;
  let about = await ask(path);
  const account = me.accounts.find(account => account.id === about.account) ?? { id: about.account };
  const recording = new Recording();
  const address = new URLSearchParams(location.search);
  /** The test that somebody chose. Without one it is the first that failed, or the one that runs now. */
  let chosen = address.get('test') ?? undefined;
  let isTimes = address.has(TIMES);
  let picked;
  let player;
  /** Whether what happened in it is here. */
  let isRead = false;
  /** Makes the tests that still run longer, up to now. */
  let grow;

  /** The test that the list has shown last. */
  let seen;

  const drawn = {};
  /** Draws a part again if what it is made of is not the same any more, so nothing moves under a hand without a reason. */
  function part(into, key, made, make) {
    const is = JSON.stringify(made);
    if (drawn[key] === is) return;
    drawn[key] = is;
    const focused = into.contains(document.activeElement) && document.activeElement;
    into.replaceChildren(...[make()].flat(3).filter(Boolean));
    // Whoever presses the same button again finds it where it was.
    const same = focused && ['aria-label', 'data-test'].filter(name => focused.hasAttribute(name)).map(name => `[${name}="${CSS.escape(focused.getAttribute(name))}"]`)[0];
    if (same) $(same, into)?.focus();
  }

  const isOn = () => about.state === 'running' || about.state === 'waiting';
  const now = () => picked?.tries.at(-1);
  const all = () => [...recording.tests.values()];

  function turn(to) {
    history.replaceState(null, '', `${location.pathname}?${new URLSearchParams(to)}`);
    draw();
  }
  const pick = test => {
    chosen = test.id;
    isTimes = false;
    turn({ test: test.id });
    if (PHONE.matches) bar.scrollIntoView({ block: 'start' });
  };

  /** A link that changes this page instead of loading it again. */
  const link = (href, given, does, ...parts) => h('a', { href: `?${new URLSearchParams(href)}`, ...given, onclick: event => {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    does();
  } }, parts);
  const item = (test, says) => link({ test: test.id }, { 'data-test': test.id, class: isBad(test) && 'bad', title: `${name(test)}, ${place(test)}` }, () => pick(test),
    test.status === 'running' && isOn() ? h('i', { class: 'dot' }) : icon(isBad(test) ? 'cross' : test.status === 'passed' ? 'tick' : test.status === 'waiting' ? 'clock' : 'dash'),
    h('span', {}, h('span', { class: 'name' }, test.titles.at(-1)), says && h('small', { title: says }, says)));

  /** Says that nothing new comes, and by that what is here may be old. */
  const lost = h('p', { class: 'lost', role: 'status' });
  const isLost = is => { lost.textContent = is ? 'No connection to the server. Trying again.' : ''; };
  const summary = h('div', { class: 'sum' });
  const tests = h('nav', { class: 'tests', 'aria-label': 'Tests' });
  const find = h('input', { type: 'search', placeholder: 'Find a test', 'aria-label': 'Find a test', oninput: () => sift() });
  const finder = h('label', { class: 'find', hidden: true }, icon('find'), find);
  /** Shows the tests with these words, and opens what they are in. */
  function sift() {
    const words = find.value.trim().toLowerCase();
    tests.classList.toggle('found', words !== '');
    for (const link of $$('a', tests)) link.hidden = !link.title.toLowerCase().includes(words);
    for (const fold of $$('details', tests)) {
      fold.hidden = !$('a:not([hidden])', fold);
      fold.open = words ? true : folds.get(fold.dataset.of) ?? fold.dataset.is === 'open';
    }
  }
  /** What somebody opened or closed. */
  const folds = new Map();
  const last = h('nav', { class: 'rest', 'aria-label': 'About this run' });
  const main = h('main', { id: 'main', class: 'panel' });
  const bar = h('div', { class: 'bar' });
  const body = h('div', { class: 'whole' });
  main.append(bar, body);

  function facts() {
    const { done, failed } = recording;
    const passed = done.filter(test => test.status === 'passed').length;
    const skipped = done.filter(test => test.status === 'skipped').length;
    const total = recording.tests.size;
    const { project = '', pull = about.pull } = recording.about;
    const [host, owner, repository] = project.split('/');
    const commit = about.commit?.slice(0, 7);
    const home = ['github.com', 'gitlab.com'].includes(host) && `https://${host}/${owner}/${repository}/${host === 'gitlab.com' ? '-/' : ''}commit/${encodeURIComponent(about.commit)}`;
    const away = (href, said) => h('a', { href, rel: 'noreferrer' }, said);
    return [
      h('p', {}, failed.length > 0 && h('b', { class: 'red' }, `${failed.length} failed`), about.state === 'running' ? h('span', {}, total ? `${done.length} of ${total} done` : 'Starts') : [passed > 0 && h('span', {}, `${passed} passed`), skipped > 0 && h('span', {}, `${skipped} skipped`)]),
      called(about) !== `Run ${about.number}` && h('p', { class: 'message', title: called(about) }, called(about)),
      h('ul', { class: 'about' }, about.branch && h('li', { title: about.branch }, about.branch), commit && h('li', {}, home ? away(home, commit) : commit), h('li', {}, about.by.name),
        about.duration !== undefined && h('li', {}, long(about.duration)), about.state === 'running' && h('li', { class: 'so-far', title: `Since ${hour(about.started)}` }, soFar()), about.state !== 'running' && h('li', { title: `${date(about.started)}, ${hour(about.started)}` }, when(about.started)),
        /^https:\/\//.test(pull) && h('li', {}, away(pull, `Pull request ${pull.split('/').at(-1)}`))),
      isOn() && account.role && account.role !== 'viewer' && h('button', { class: 'button stop', onclick: () =>
        sure(`Stop run ${about.number}?`, 'What is here already stays. A command on somebody’s own computer ends within 15 seconds.', 'Stop', async () => {
          await ask(`${path}/stop`, { method: 'POST' });
          await refresh();
        }) }, 'Stop'),
    ];
  }

  /** The tests that failed by their cause, those with the same one first. */
  const causes = () => [...Map.groupBy(recording.failed, cause)].sort(([, a], [, b]) => (b.length > 1) - (a.length > 1));
  const soFar = () => `${long(Math.max(0, Math.floor((Date.now() - about.started) / 1000) * 1000)).replace(/\.\d+s/, 's')} so far`;

  function listed() {
    const fold = (of, isOpen, said, some, given) => h('details', { 'data-of': of, 'data-is': isOpen && 'open', open: folds.get(of) ?? isOpen, ...given }, h('summary', { onclick: event => { if (!find.value) folds.set(of, !event.currentTarget.parentElement.open); } }, said), some.map(test => item(test)));
    const of = (state, isOpen) => {
      const some = recording.done.filter(test => test.status === state);
      return some.length > 0 && fold(state, isOpen, `${some.length} ${state}`, some);
    };
    // On a phone the page beside this list has them.
    const isGreen = !isOn() && !recording.failed.length && !(PHONE.matches && about.state === 'passed');
    const groups = causes();
    const failed = groups.map(([of, some], at) => {
      const said = failure(reason(some[0].tries.at(-1)));
      if (some.length === 1) return [groups[at - 1]?.[1].length > 1 && h('p', { class: 'others' }, 'Other failures'), item(some[0], said)];
      return fold(of, some.length <= MANY, [h('span', {}, said), h('small', {}, count(some.length, 'test'))], some, { class: 'cause', title: said });
    });
    finder.hidden = recording.tests.size <= MANY;
    const waiting = isOn() ? all().filter(test => test.status === 'waiting') : [];
    return [failed, all().filter(test => test.status === 'running').map(test => item(test)), waiting.length > 0 && fold('waiting', false, `${waiting.length} waiting`, waiting), of('passed', isGreen), of('skipped')];
  }

  /** Those that failed, in the order that they stand in. */
  const listedFailed = () => causes().flatMap(([, some]) => some);

  function top() {
    if (isTimes) return h('h1', {}, 'Tests over time');
    if (!picked) return h('h1', { class: 'again' }, `Run ${about.number}`);
    const held = about.held?.find(held => held.test === picked.id && held.until > Date.now());
    const at = held && reason(now()).step;
    const from = at ? `step ${at}` : 'where it stopped';
    const dialog = held && h('dialog', { 'aria-labelledby': 'carry-on' }, h('h2', { id: 'carry-on' }, `Carry on from ${from}`),
      h('p', {}, 'Fix the test or the app on your computer, then run this. The steps before it are not done again. Once the test passes, it runs once more from the start.'),
      command(`everytest check ${place(picked)}`), h('p', {}, `After ${hour(held.until)} it starts from the first step.`),
      h('form', { method: 'dialog' }, h('button', { class: 'button' }, 'Close')));
    const some = isBad(picked) ? listedFailed() : recording.done;
    const index = some.indexOf(picked);
    const go = (by, said, drawn) => h('button', { class: 'turn', 'aria-label': said, disabled: !some[index + by], onclick: () => pick(some[index + by]) }, icon(drawn));
    return [h('span', { class: 'file', title: place(picked) }, place(picked)), h('span', { class: 'slash', 'aria-hidden': 'true' }, '/'), h('h1', { title: name(picked) }, picked.titles.at(-1)),
      index >= 0 && h('div', { class: 'turns' }, h('span', {}, `${index + 1} of ${some.length}${isBad(picked) ? ' failed' : ''}`), go(-1, 'The test before', 'left'), go(1, 'The next test', 'right')), !isBad(picked) && h('span', { class: 'how' }, SAID[picked.status]),
      held && h('div', { class: 'tools' }, h('span', {}, `The machine waits until ${hour(held.until)}`), h('button', { class: 'button', onclick: () => dialog.showModal() }, `Carry on from ${from}`)), dialog];
  }

  /** The runs of the account that go on, which one that waits is behind. */
  let before = [];
  const ahead = () => [h('p', {}, before.length ? 'It starts by itself when there is room. These go on now:' : 'It starts by itself when there is room.'),
    before.length > 0 && h('ul', { class: 'ahead' }, before.map(run => h('li', {}, h('a', { href: `/runs/${encodeURIComponent(run.id)}` }, `Run ${run.number}`), ` ${run.project}`)))];

  /** What there is to say about a run that has no test to show. */
  function nothing() {
    const why = about.why && h('p', {}, sentence(about.why));
    const total = recording.tests.size || about.tests;
    if (!isRead && about.tests > 0 && !isOn() && about.state !== 'refused') return null;
    if (about.state === 'waiting') return middle('clock', called(about), why, ahead());
    if (about.state === 'refused') return middle('warn', 'Not started', why, h('p', {}, h('a', { href: `/${account.id}/machines` }, 'What is used, and what one run gets')), h('p', {}, 'Run it on your own computer:'), command('everytest check'));
    if (about.state === 'running') return middle('dot', total ? 'Running' : 'Starts');
    if (about.state === 'stopped') return middle('warn', 'Stopped', why ?? h('p', {}, 'The server heard no more of it before all of its tests were done.'), total > 0 && h('p', {}, `${recording.done.length} of ${count(total, 'test')} ran.`),
      /^nothing was heard/.test(about.why) && [h('p', {}, 'The computer with the tests went off or lost its network, or the command was ended there. Run it again:'), command('everytest check')]);
    if (recording.problem) return middle('cross', about.state === 'failed' ? 'Failed' : 'No test ran', h('p', {}, recording.problem));
    if (!total) return middle('warn', 'No test ran', h('p', {}, 'Look at which files and names the command was given.'));
    if (about.state === 'passed') return lengths(total);
    return middle('cross', 'Failed');
  }

  /** Each test of a run in which all is well, the longest first. */
  function lengths(total) {
    const passed = recording.done.filter(test => test.status === 'passed');
    const skipped = total - passed.length;
    const took = test => test.tries.at(-1)?.duration ?? 0;
    const most = Math.max(1, ...passed.map(took));
    return h('div', { class: 'flat lengths' },
      h('h2', {}, icon('tick'), !passed.length ? 'All tests were skipped' : passed.length === 1 ? 'The one test passed' : `All ${passed.length} tests passed`),
      h('p', { class: 'soft' }, `In ${long(about.duration ?? recording.length)}${skipped > 0 ? `, ${skipped} skipped` : ''}. The longest first:`),
      h('ol', {}, passed.sort((a, b) => took(b) - took(a)).map(test => h('li', {}, link({ test: test.id }, { title: name(test) }, () => pick(test),
        h('span', {}, test.titles.at(-1)), h('small', {}, place(test)), h('i', { style: { '--share': took(test) / most } }), h('em', {}, long(took(test))))))));
  }

  function one() {
    player?.stop();
    player = undefined;
    grow = undefined;
    if (isTimes) return times();
    if (!picked) return nothing();
    const said = (about.state === 'stopped' && about.why && `Stopped: ${about.why}`) || recording.problem || (isOn() && about.why);
    const notice = said && h('p', { class: 'notice' }, sentence(said));
    if (!picked.tries.length || picked.status === 'skipped') return [notice, middle(picked.status === 'skipped' ? 'dash' : 'clock', picked.status === 'skipped' ? 'Skipped' : 'Not started yet')];
    player = replay(id, picked, now(), picked.status === 'running');
    return [notice, player.parts];
  }

  /** When each test ran, those of each worker together. */
  function times() {
    const tries = all().flatMap(test => test.tries.map((one, at) => ({ test, one, isLast: at === test.tries.length - 1 }))).sort((a, b) => a.one.at - b.one.at);
    if (!tries.length) return middle('dash', 'No test ran');
    const { length } = recording;
    const workers = [...new Set(tries.map(({ one }) => one.worker))].sort((a, b) => a - b);
    const bars = [];
    const block = ({ test, one, isLast }) => {
      const goesOn = isLast && test.status === 'running';
      const words = `${name(test)}, ${isLast ? SAID[test.status] : 'failed, and ran again'}${goesOn ? '' : `, ${long(one.duration)}`}`;
      const bar = h('i', { class: isLast && !isBad(test) ? goesOn && 'on' : 'bad' });
      bars.push({ bar, one, goesOn });
      return link({ test: test.id }, { title: words, 'aria-label': words }, () => pick(test), h('span', {}, test.titles.at(-1)), h('span', { class: 'span' }, bar));
    };
    const lanes = workers.map((worker, at) => h('div', { class: 'lane', role: 'group', 'aria-label': `Worker ${at + 1}` }, workers.length > 1 && h('small', { 'aria-hidden': 'true' }, `Worker ${at + 1}`), tries.filter(({ one }) => one.worker === worker).map(block)));
    let scale;
    const set = length => {
      const next = ticks(length);
      scale?.replaceWith(next);
      scale = next;
      for (const { bar, one, goesOn } of bars) {
        bar.style.left = `${(one.at / length) * 100}%`;
        bar.style.width = `${((goesOn ? length - one.at : one.duration) / length) * 100}%`;
      }
    };
    const upTo = () => (isOn() ? Math.max(length, recording.now) : length);
    set(upTo());
    if (isOn()) grow = () => set(upTo());
    return h('div', { class: 'times' }, scale, lanes);
  }

  function draw() {
    const running = isOn() && all().find(test => test.status === 'running');
    // One that runs is followed until another does, and left for the first that fails.
    const follows = isOn() ? (picked?.status === 'running' ? picked : running ?? picked) : undefined;
    picked = isTimes ? undefined : recording.tests.get(chosen) ?? listedFailed()[0] ?? follows;
    const { done, failed, problem } = recording;
    const state = [about, done.length, failed.length, all().filter(test => test.status === 'running').map(test => test.id), problem, all().length];
    part(summary, 'summary', [state, recording.about], facts);
    part(tests, 'tests', state, listed);
    if (find.value) sift();
    for (const link of $$('a', tests)) {
      if (link.dataset.test === picked?.id) link.setAttribute('aria-current', 'true');
      else link.removeAttribute('aria-current');
    }
    let isTurned = false;
    // The test that is open can always be seen in the list.
    if (picked?.id !== seen) {
      seen = picked?.id;
      const link = seen && $('[aria-current]', tests);
      // Many with one cause stay folded until somebody chooses one of them.
      const fold = link && chosen && link.closest('details');
      if (fold) {
        folds.set(fold.dataset.of, true);
        fold.open = true;
      }
      if (PHONE.matches) isTurned = Boolean(link && chosen);
      else link?.scrollIntoView({ block: 'nearest' });
    }
    part(last, 'last', isTimes, () => [link({ [TIMES]: '' }, { 'aria-current': isTimes && 'page' }, () => { isTimes = true; turn({ [TIMES]: '' }); }, 'Tests over time'), h('a', { href: runsOf(account, about.project) }, `Runs of ${about.project}`)]);
    part(bar, 'bar', [isTimes, state, picked?.id, picked?.status], top);
    const live = picked?.status === 'running' && [now().steps.map(step => step.duration), now().frames.length];
    part(body, 'body', isTimes ? [TIMES, recording.length, recording.tries, state] : picked ? [picked.id, picked.status, picked.tries.length, live, about.why, problem] : [state, recording.length, isRead, before.map(run => run.id)], one);
    // On a phone the list is above what it opens.
    if (isTurned) bar.scrollIntoView({ block: 'start' });
    document.title = `${isTimes ? 'Tests over time' : picked ? picked.titles.at(-1) : `Run ${about.number}`} · EveryTest`;
  }

  async function refresh() {
    about = await ask(path);
    if (about.state === 'waiting') before = (await ask(`/accounts/${account.id}/runs?limit=20`)).runs.filter(run => run.state === 'running');
    draw();
  }

  show(`Run ${about.number}`, h('header', { class: 'side of-run' }, h('div', { class: 'brand' }, h('a', { class: 'back', href: listLeft(account), 'aria-label': `Run ${about.number}, back to the runs` }, icon('left'), `Run ${about.number}`)), lost, summary, finder, tests, last), main);
  addEventListener('keydown', event => {
    if (event.metaKey || event.ctrlKey || event.altKey || $('dialog[open]')) return;
    if (event.target.closest('input:not([type=range]), select, textarea') || (event.key === ' ' && event.target.closest('button, a, summary'))) return;
    if (event.key === 'c') $('.why .button')?.click();
    if (!player || ![' ', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return;
    event.preventDefault();
    player.key(event.key);
  });
  draw();
  if (about.state === 'refused') return;
  setInterval(() => {
    if (lost.textContent) return;
    grow?.();
    const far = $('.so-far', summary);
    if (far && far.textContent !== soFar()) far.textContent = soFar();
  }, 250);

  // A run that waits has nothing to tell yet, and one that was stopped ends without a word.
  let later;
  const heard = () => { later ??= requestAnimationFrame(() => { later = undefined; isRead = true; draw(); }); };
  while (about.state === 'waiting') {
    await refresh().then(() => isLost(false), () => isLost(true));
    if (about.state === 'waiting') await new Promise(done => setTimeout(done, 3000));
  }
  if (about.state === 'refused') return;
  await follow(`/v1${path}/events`, recording, heard, !isOn(), async () => {
    await refresh();
    return !isOn();
  }, isLost);
  isRead = true;
  draw();
}
