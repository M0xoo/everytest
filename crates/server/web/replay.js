// One test again: its steps on a line of time, and what the screen showed then.
import { $$, h, icon, long, marked } from './page.js';
import { picture } from './fixes.js';
import { reason, steps } from './recording.js';
import { failure, plain } from './words.js';

const THUMBS = 20;
/** No replay takes longer than this, however long the test waited. */
const LONGEST = 10_000;

/** Marks on a line of time, not more than eight. */
export function ticks(length) {
  const step = [1, 2, 5].flatMap((_, at, all) => [0, 1, 2, 3, 4, 5, 6].map(power => all[at] * 10 ** power)).sort((a, b) => a - b).find(step => length / step <= 8) ?? length;
  const marks = Array.from({ length: Math.ceil(length / step) }, (_, at) => at * step);
  return h('div', { class: 'ticks', 'aria-hidden': 'true' }, marks.map(mark => h('span', { class: mark / length > .9 && 'late', style: { left: `${(mark / length) * 100}%` } }, length < 1000 ? `${mark} ms` : `${mark / 1000} s`)));
}

const source = (run, frame) => (frame.file ? picture(run, frame.file) : `data:image/png;base64,${frame.picture}`);
const isPicture = frame => frame && frame.text === undefined;

function why(test, one, step) {
  const { title } = reason(one);
  const own = one.errors.map(error => error.message.trim());
  return h('div', { class: 'why' },
    h('p', {}, marked(failure({ ...reason(one), step: undefined }))),
    title && title !== step?.title && h('code', {}, title),
    own.length > 0 && h('details', {}, h('summary', {}, 'The whole error'), h('pre', { tabindex: 0 }, own.join('\n\n'))),
    one.pageErrors?.length > 0 && h('p', {}, 'An error in the page: ', h('code', {}, one.pageErrors.join('\n'))));
}

/** Answers with what to show and what the keys do. */
export function replay(run, test, one) {
  const isBad = test.status === 'failed' || test.status === 'timedOut';
  const all = steps(one);
  const failed = isBad ? all.findLast(step => step.blamed) : undefined;
  const length = Math.max(1, one.duration, ...all.map(step => step.start + (step.duration ?? 0)));
  const frames = one.frames;
  // Often only the last screen is kept. It says nothing about the steps before.
  const isLastOnly = frames.length === 1 && isPicture(frames[0]) && all.length > 1;
  const from = isLastOnly ? Math.min(frames[0].at, failed?.start ?? length) : 0;
  const frameAt = time => (time < from ? undefined : frames.findLast(frame => frame.at <= time) ?? frames[0]);
  const stepAt = time => all.findLast(step => step.start <= time) ?? all[0];
  const share = time => `${(time / length) * 100}%`;

  const RECORD = h('code', {}, 'everytest check --record pictures');
  const image = h('img', { alt: '' });
  const text = h('pre', { class: 'terminal', tabindex: 0 });
  const box = h('i', { hidden: true });
  const label = h('b', { hidden: true });
  const screen = h('div', { class: 'screen' }, frames.length ? [image, text, box, label, isLastOnly && h('p', { class: 'soft early' }, 'Only the last screen was kept. ', RECORD, ' keeps those of all steps.')]
    : h('p', { class: 'soft' }, isBad ? 'This test showed no screen.' : ['No screens are kept of tests that pass. ', RECORD, ' keeps them.']));
  const clock = h('output', {});
  const time = h('input', { type: 'range', min: 0, max: length, step: 'any', 'aria-label': `Time in the replay of ${test.titles.at(-1)}` });
  const line = h('div', { class: 'one' },
    h('div', { class: 'parts' }, all.map(step =>
      h('span', { class: step === failed && 'bad', title: `${step.number} ${plain(step.title)}, ${long(step.duration ?? 0)}`, style: { left: share(step.start), width: share(step.duration ?? 0) } }, step === failed ? `${step.number} ${plain(step.title)}` : step.number))),
    frames.some(isPicture) && !isLastOnly && h('div', { class: 'reel', 'aria-hidden': 'true' }, Array.from({ length: THUMBS }, (_, at) => {
      const frame = frameAt((at / THUMBS) * length);
      return isPicture(frame) ? h('img', { src: source(run, frame), alt: '' }) : h('span', {});
    })),
    h('i', { class: 'head' }), time);
  const list = h('ol', { class: 'steps', 'aria-label': 'Steps' }, all.map(step =>
    h('li', { class: step === failed && 'bad' },
      h('button', { onclick: () => { stop(); go(step === failed ? length : step.start); } },
        h('span', { class: 'number' }, step.number, step === failed && icon('cross')),
        h('span', {}, h('b', {}, plain(step.title)), plain(step.title) !== step.title && h('code', {}, step.title)),
        h('em', {}, step.kept ? 'kept' : long(step.duration ?? 0))),
      step === failed && why(test, one, step))),
    isBad && !failed && h('li', { class: 'bad' }, why(test, one)));
  const play = h('button', { class: 'play', 'aria-label': 'Play the replay', onclick: () => (playing ? stop() : start()) }, icon('play'));

  let now = 0;
  let playing = 0;
  let shown;
  let step;
  function go(to) {
    now = Math.max(0, Math.min(length, to));
    time.value = now;
    line.style.setProperty('--at', now / length);
    clock.textContent = long(now);
    const frame = frameAt(now);
    screen.classList.toggle('is-early', isLastOnly && !frame);
    if (frame && frame !== shown) {
      shown = frame;
      image.hidden = !isPicture(frame);
      text.hidden = !image.hidden;
      if (isPicture(frame)) image.src = source(run, frame);
      else text.textContent = frame.text;
    }
    // Where things are is known for the end only.
    const area = isBad && frame === frames.at(-1) && now >= (failed?.start ?? length) && one.seen?.size && one.seen.similar_areas?.[0];
    for (const mark of [box, label]) mark.hidden = !area || !isPicture(frame);
    if (area) {
      const [width, height] = one.seen.size;
      const [left, top, wide, high] = [area[0] / width, area[1] / height, area[2] / width, area[3] / height].map(part => `${part * 100}%`);
      for (const [property, to] of Object.entries({ left, top, width: wide, height: high })) box.style.setProperty(property, to);
      label.style.setProperty('left', left);
      label.style.setProperty('max-width', `calc(100% - ${left})`);
      label.style.setProperty('top', `calc(${top} + ${high} + 8px)`);
      label.textContent = `closest: ${one.seen.similar[0]}`;
    }
    const next = stepAt(now);
    time.setAttribute('aria-valuetext', `${long(now)}${next ? `, step ${next.number}: ${plain(next.title)}` : ''}`);
    if (next === step) return;
    step = next;
    $$('li > button', list).forEach((button, at) => {
      if (all[at] === step) button.setAttribute('aria-current', 'step');
      else button.removeAttribute('aria-current');
    });
    image.alt = `The screen at step ${step.number}, ${plain(step.title)}`;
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
  go(length);

  return {
    timeline: [ticks(length), line],
    stage: h('div', { class: 'columns' },
      h('div', { class: 'film' }, screen, frames.length > 0 && h('div', { class: 'player' }, play, h('span', { class: 'soft' }, 'Replay the test'), clock)), list),
    stop,
    isFilm: frames.length > 0,
    key(name) {
      if (name === ' ') return frames.length && (playing ? stop() : start());
      stop();
      const at = all.indexOf(step) + (name === 'ArrowRight' ? 1 : -1);
      if (all[at]) go(all[at].start);
    },
  };
}
