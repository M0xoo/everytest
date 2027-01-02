// One test again: the screen, its steps, and one line of time below.
import { $$, copy, h, icon, long, middle, PHONE, picture } from './page.js';
import { forAgent, reason, steps } from './recording.js';
import { failure, plain } from './words.js';

/** No replay takes longer than this, however long the test waited. */
const LONGEST = 10_000;

/** Marks on a line of time, not more than eight. */
export function ticks(length) {
  const step = [1, 2, 5].flatMap((_, at, all) => [0, 1, 2, 3, 4, 5, 6].map(power => all[at] * 10 ** power)).sort((a, b) => a - b).find(step => length / step <= 8) ?? length;
  const marks = Array.from({ length: Math.ceil(length / step) }, (_, at) => at * step);
  return h('div', { class: 'ticks', 'aria-hidden': 'true' }, marks.filter(mark => mark / length <= .94).map(mark => h('span', { style: { left: `${(mark / length) * 100}%` } }, length < 1000 ? `${mark}ms` : `${mark / 1000}s`)));
}

const source = (run, frame) => (frame.file ? picture(run, frame.file) : `data:image/png;base64,${frame.picture}`);
const isPicture = frame => frame && frame.text === undefined;

function why(test, one, step) {
  const about = reason(one);
  const own = one.errors.map(error => error.message.trim());
  const { file, line } = one.errors.find(error => error.file) ?? test;
  return h('div', { class: 'why' }, h('p', {}, failure(about), ' ', h('code', {}, `${file}:${line}`)),
    about.title && about.title !== step?.title && h('code', {}, about.title),
    own.length > 0 && h('details', {}, h('summary', {}, 'The whole error'), h('pre', { tabindex: 0 }, own.join('\n\n'))),
    h('div', { class: 'row' }, h('button', { class: 'button', title: 'C', onclick: () => copy(forAgent(test, one), 'Copied. Paste it to your agent.') }, icon('copy'), 'Copy for agent'),
      h('button', { class: 'button', onclick: () => copy(`${location.origin}${location.pathname}?${new URLSearchParams({ test: test.id })}`) }, icon('link'), 'Copy link')));
}

function path(url) {
  const { pathname, search } = URL.canParse(url) ? new URL(url) : { pathname: url, search: '' };
  return pathname + search;
}
const isLost = ({ status, error }) => Boolean(error) || status >= 400;
const request = ({ url, method, status, error, duration }) =>
  h('li', { class: isLost({ status, error }) && 'bad', title: url }, h('b', {}, status ?? 'none'), h('code', {}, method === 'GET' ? path(url) : `${method} ${path(url)}`, error && h('small', {}, error)), h('em', {}, long(duration)));

/** What is open beside the screen stays so for the next test. */
let open = 'Steps';

/** Answers with what to show and what the keys do. A test that `goesOn` is shown as far as it is. */
export function replay(run, test, one, goesOn) {
  const isBad = test.status === 'failed' || test.status === 'timedOut';
  const all = steps(one);
  const failed = isBad ? all.findLast(step => step.blamed) : undefined;
  const { frames } = one;
  if (!all.length && !frames.length && !isBad && !goesOn) return { parts: [middle('tick', 'Passed', h('p', {}, `In ${long(one.duration)}. This test has no steps.`))], stop() {}, key() {} };
  const length = Math.max(1, one.duration, ...all.map(step => step.start + (step.duration ?? 0)), ...(goesOn ? frames.map(frame => frame.at) : []));
  // Often only the last screen is kept. It says nothing about the steps before.
  const isLastOnly = !goesOn && frames.length === 1 && isPicture(frames[0]) && all.length > 1;
  const from = isLastOnly ? Math.min(frames[0].at, failed?.start ?? length) : 0;
  const frameAt = time => (time < from ? undefined : frames.findLast(frame => frame.at <= time) ?? frames[0]);
  const stepAt = time => all.findLast(step => step.start <= time) ?? all[0];
  /** When the screen shows what a step did: with the first picture after it, if that comes before the next step. */
  const after = step => {
    if (step === failed) return length;
    const end = step.start + (step.duration ?? 0);
    const next = all.find(other => other.start >= end && other !== step)?.start ?? length;
    return frames.find(frame => frame.at >= end && frame.at <= next)?.at ?? end;
  };
  const share = time => `${(time / length) * 100}%`;

  const RECORD = h('code', { class: 'whole-word' }, 'everytest check --record pictures');
  const image = h('img', { alt: '' });
  const box = h('i', { hidden: true });
  const shot = h('div', { class: 'shot' }, image, box);
  const text = h('pre', { class: 'terminal', tabindex: 0 });
  /** The frames whose picture the server does not have any more. */
  const lost = new Set();
  const gone = h('p', { class: 'soft', hidden: true }, 'The server does not have this picture. It was over 4 MB, or is removed by now.');
  image.addEventListener('error', () => {
    lost.add(shown);
    shot.hidden = true;
    gone.hidden = false;
  });
  const early = h('p', { class: 'soft' }, 'Only the last screen was kept. ', RECORD, ' keeps those of all steps.');
  const screen = h('div', { class: frames.length ? 'screen' : 'no-screen' }, frames.length ? [shot, gone, text, early]
    : h('p', { class: 'soft' }, one.unseen ? `There is no picture of this failure. ${one.unseen}` : isBad || goesOn ? 'This test showed no screen.' : ['No screens are kept of tests that pass. ', RECORD, ' keeps them.']));

  const reasons = isBad && why(test, one, failed);
  const above = h('div', { class: 'above', hidden: true });
  const below = isBad && h('li', { class: 'bad' });
  const list = h('ol', { class: 'steps', 'aria-label': 'Steps' }, all.map(step => {
    const isOn = step.duration === undefined;
    const item = step === failed ? below : h('li', {});
    item.append(
      h('button', { onclick: () => { stop(); go(after(step), step); } },
        isOn && goesOn ? h('i', { class: 'dot' }) : icon(step === failed ? 'cross' : isOn ? 'dash' : 'tick'),
        h('span', {}, h('b', {}, plain(step.title)), plain(step.title) !== step.title && h('code', { title: step.title }, step.title)),
        h('em', {}, step.kept ? 'kept' : isOn ? (goesOn ? '' : 'not ended') : long(step.duration))));
    return item;
  }), !failed && below);
  function settle() {
    if (!isBad) return;
    above.hidden = !PHONE.matches;
    (PHONE.matches ? above : below).append(reasons);
  }
  settle();
  PHONE.addEventListener('change', settle);
  const pageErrors = one.pageErrors ?? [];
  // Only those that have something in them.
  const tabs = Object.fromEntries(Object.entries({
    Steps: [0, 0, all.length || isBad ? list : h('p', { class: 'none' }, 'This test has no steps.')],
    Network: [one.requests.length, one.requests.filter(isLost).length, h('ul', { class: 'requests' }, one.requests.map(request))],
    Console: [pageErrors.length, pageErrors.length, h('ul', { class: 'errors' }, pageErrors.map(error => h('li', {}, h('pre', {}, error))))],
  }).filter(([name, [number]]) => name === 'Steps' || number > 0));
  const beside = h('div', { class: 'beside' }, h('div', { class: 'tabs', role: 'group', 'aria-label': 'About this test' }, Object.entries(tabs).map(([name, [number, lost]]) =>
    h('button', { 'data-tab': name, onclick: () => turn(name) }, name, number > 0 && h('small', { class: lost > 0 && 'red' }, ` ${name === 'Network' && lost ? `${number}, ${lost} failed` : number}`)))), Object.values(tabs).map(([, , content]) => content));
  function turn(name) {
    open = name;
    for (const [other, [, , content]] of Object.entries(tabs)) content.hidden = other !== name;
    for (const button of $$('.tabs button', beside)) button.setAttribute('aria-pressed', String(button.dataset.tab === name));
  }
  // What is open stays so for the next test that has it.
  const wanted = open;
  turn(tabs[wanted] ? wanted : 'Steps');
  open = wanted;

  const time = h('input', { type: 'range', min: 0, max: length, step: 'any', 'aria-label': `Time in the replay of ${test.titles.at(-1)}` });
  const track = h('div', { class: 'track' }, all.map(step =>
    h('span', { class: step === failed && 'bad', title: `${plain(step.title)}, ${long(step.duration ?? 0)}`, style: { left: share(step.start), width: share(step.duration ?? (goesOn ? length - step.start : 0)) } }, step === failed && plain(step.title))),
  h('i', { class: 'head' }), time);
  const clock = h('output', {});
  const play = h('button', { class: 'play', title: 'Space. The keys ← and → go to the step before and the next one', 'aria-label': 'Play the replay', onclick: () => (playing ? stop() : start()) }, icon('play'));

  let now = 0;
  let playing = 0;
  let shown;
  let step;
  function go(to, chosen) {
    now = Math.max(0, Math.min(length, to));
    time.value = now;
    track.style.setProperty('--at', now / length);
    clock.textContent = long(now);
    const frame = frameAt(now);
    early.hidden = !isLastOnly || frame !== undefined;
    shot.hidden = !isPicture(frame) || lost.has(frame);
    gone.hidden = !lost.has(frame);
    text.hidden = !frame || isPicture(frame);
    if (frame && frame !== shown) {
      shown = frame;
      if (isPicture(frame)) image.src = source(run, frame);
      else text.textContent = frame.text;
    }
    // Where things are is known for the end only.
    const area = isBad && frame === frames.at(-1) && now >= (failed?.start ?? length) && one.seen?.size && one.seen.similar_areas?.[0];
    box.hidden = !area;
    if (area) {
      const [width, height] = one.seen.size;
      box.title = `The closest: ${one.seen.similar[0]}`;
      for (const [property, to] of Object.entries({ left: area[0] / width, top: area[1] / height, width: area[2] / width, height: area[3] / height })) box.style.setProperty(property, `${to * 100}%`);
    }
    const next = chosen ?? stepAt(now);
    time.setAttribute('aria-valuetext', `${long(now)}${next ? `, ${plain(next.title)}` : ''}`);
    if (next === step) return;
    step = next;
    $$('li > button', list).forEach((button, at) => {
      if (all[at] === step) button.setAttribute('aria-current', 'step');
      else button.removeAttribute('aria-current');
    });
    image.alt = `The screen after “${plain(step.title)}”`;
  }
  function stop() {
    cancelAnimationFrame(playing);
    playing = 0;
    play.replaceChildren(icon('play'));
    play.setAttribute('aria-label', 'Play the replay');
  }
  function start() {
    if (now >= length) go(0);
    const speed = Math.max(1, length / LONGEST);
    let last = performance.now();
    const tick = at => {
      go(now + (at - last) * speed);
      last = at;
      if (now >= length) stop();
      else playing = requestAnimationFrame(tick);
    };
    playing = requestAnimationFrame(tick);
    play.replaceChildren(icon('pause'));
    play.setAttribute('aria-label', 'Pause the replay');
  }
  time.addEventListener('input', () => { stop(); go(Number(time.value)); });
  go(length, failed);

  return {
    parts: [above, h('div', { class: frames.length ? 'stage' : 'stage bare' }, screen, beside),
      (all.length > 1 || frames.length > 1) && !goesOn && h('div', { class: 'time' }, h('div', { class: 'player' }, frames.length > 1 && play, clock), h('div', {}, ticks(length), track))],
    stop() {
      stop();
      PHONE.removeEventListener('change', settle);
    },
    key(name) {
      if (name === ' ') return frames.length > 1 && (playing ? stop() : start());
      stop();
      const next = all[all.indexOf(step) + (name === 'ArrowRight' ? 1 : -1)];
      if (next) go(after(next), next);
    },
  };
}
