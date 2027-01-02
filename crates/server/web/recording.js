// Puts the events of a run together: crates/protocol/src/event.rs says what each of them is.

const isOver = test => test.status !== 'waiting' && test.status !== 'running';

export class Recording {
  tests = new Map();
  finished = false;
  problem = undefined;
  /** What the command says of itself. */
  about = {};
  #last = { at: 0, heard: performance.now() };

  hear(event) {
    if (event.event === 'run') this.about = event;
    if (event.event === 'found') for (const listed of event.tests) this.tests.set(listed.id, { ...listed, status: 'waiting', tries: [] });
    if (event.event === 'finished') [this.finished, this.problem] = [true, event.problem];
    const test = this.tests.get(event.test);
    if (!test) return;
    if (event.event === 'began') {
      test.status = 'running';
      this.#reached(event.at);
      test.tries.push({ at: event.at, worker: event.worker, duration: 0, steps: [], frames: [], requests: [], errors: [], carriesOn: event.carries_on });
      return;
    }
    const now = test.tries.at(-1);
    if (!now) return;
    this.#reached(now.at + (event.event === 'step_began' ? event.start : event.event === 'screen' ? event.at : event.event === 'ended' ? event.duration : 0));
    if (event.event === 'step_began') now.steps.push({ id: event.step, parent: event.parent, title: event.title, kind: event.kind, start: event.start, file: event.file, line: event.line });
    if (event.event === 'step_ended') {
      const step = now.steps.findLast(step => step.id === event.step);
      if (step) Object.assign(step, { duration: event.duration, error: event.error ?? undefined, title: event.title ?? step.title, kept: event.kept });
    }
    if (event.event === 'screen') now.frames.push({ at: event.at, ...event.shows });
    if (event.event === 'request') now.requests.push(event);
    if (event.event === 'seen') now.seen = event.view;
    if (event.event === 'ended') {
      Object.assign(now, { duration: event.duration, errors: event.errors, pageErrors: event.page_errors, unseen: event.annotations?.find(note => note.type === 'no picture')?.description });
      test.status = event.status;
      test.held = event.kept;
    }
  }

  get done() {
    return [...this.tests.values()].filter(isOver);
  }

  get failed() {
    return this.done.filter(test => test.status === 'failed' || test.status === 'timedOut');
  }

  /** How long it has been going on. What it said last may be a while ago. */
  get now() {
    return this.#last.at + performance.now() - this.#last.heard;
  }

  #reached(at) {
    if (at > this.now) this.#last = { at, heard: performance.now() };
  }

  /** How often a test began, again or for the first time. */
  get tries() {
    return [...this.tests.values()].reduce((sum, test) => sum + test.tries.length, 0);
  }

  /** How long it took so far, by its tests. */
  get length() {
    return Math.max(1, ...[...this.tests.values()].flatMap(test => test.tries.map(one => one.at + one.duration)));
  }
}

/** The steps that are not a part of another one, with a number each. Of a part that failed, `why` says it. */
export function steps(one) {
  const inside = id => one.steps.filter(step => step.parent === id);
  const blamed = step => inside(step.id).map(blamed).find(Boolean) ?? (step.error === undefined ? undefined : step);
  return inside(0).map((step, at) => ({ ...step, number: at + 1, blamed: blamed(step) }));
}

/** What went wrong in a test, as `failure` in words.js wants it. */
export function reason(one) {
  // The test may have caught the error of a step, and failed for another reason.
  const isReason = step => step.blamed && (!one.errors.length || one.errors.some(error => error.message.includes(step.blamed.error)));
  const step = steps(one).findLast(isReason);
  // A step has the first line of its error only.
  const whole = step && one.errors.find(error => error.message.includes(step.blamed.error));
  return {
    step: step?.number,
    title: step?.blamed.title,
    error: whole?.message ?? step?.blamed.error ?? one.errors[0]?.message ?? 'The test failed, and nothing says why.',
    similar: one.seen?.similar ?? [],
  };
}

/** Tests with the same cause are one thing to fix. */
export function cause(test) {
  const { title, error, similar } = reason(test.tries.at(-1));
  return JSON.stringify([title, (title === undefined ? error : error.split('\n')[0]).replace(/\d+(\.\d+)?\s?m?s\b/g, ''), similar[0]]);
}

export const name = test => test.titles.join(' › ');
export const place = test => `${test.file}:${test.line}`;

/** All that an agent needs to go on from here. */
export function forAgent(test, one) {
  const said = [`The test "${name(test)}" in ${place(test)} fails.`, ''];
  for (const error of one.errors) said.push(error.message.trim(), ...(error.file ? [`at ${error.file}:${error.line}`] : []), '');
  said.push('Steps:', ...one.steps.map(step => `${step.error === undefined ? '✓' : '✗'} ${step.title} ${Math.round(step.duration ?? 0)}ms`));
  if (one.seen) said.push('', `On the screen then: ${[one.seen.title, one.seen.url].filter(Boolean).join(' ')}`, ...one.seen.lines);
  if (one.seen?.similar.length) said.push('', `The closest: ${one.seen.similar.join(', ')}`);
  for (const error of one.pageErrors ?? []) said.push('', `An error in the page: ${error}`);
  said.push('', 'After your fix, run:', `everytest check ${place(test)}`);
  return said.join('\n');
}

/**
 * Hears the events of a run as they come, until there are no more. `heard` is called after every handful, and `isOver` finds out
 * whether the run is. An answer may end before the run does, as some servers only tell what there is: then it asks again. `lost` hears
 * whether the server cannot be reached. One try that fails is none, as a long answer may be broken off on its way.
 */
export async function follow(path, recording, heard, isLast, isOver, lost) {
  let lines = 0;
  let failed = 0;
  for (let pause = 500; ; pause = Math.min(pause * 2, 10_000)) {
    try {
      const answer = await fetch(`${path}?from=${lines}`);
      if (answer.status === 404) return;
      if (!answer.ok) throw new Error(`the server answers ${answer.status}`);
      failed = 0;
      lost(false);
      const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
      let rest = '';
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        const parts = (rest + value).split('\n');
        rest = parts.pop();
        for (const line of parts) {
          lines++;
          if (line) recording.hear(JSON.parse(line));
        }
        heard();
        pause = 500;
      }
      if (isLast) return;
      isLast = await isOver();
      if (!isLast) await new Promise(done => setTimeout(done, 2000));
    } catch {
      lost(++failed > 1);
      await new Promise(done => setTimeout(done, pause));
    }
  }
}
