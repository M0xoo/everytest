// Functions of a test that pages can call.
import { current } from './current.mjs';
import { pack, unpack } from './values.mjs';

// These run in the page.
const install = (name) => {
  if (!globalThis.__everytest) Object.defineProperty(globalThis, '__everytest', { value: { last: 0, waiting: new Map() } });
  const calls = globalThis.__everytest;
  const send = globalThis.__everytest_call;
  globalThis[name] = (...given) =>
    new Promise((resolve, reject) => {
      const id = ++calls.last;
      calls.waiting.set(id, { resolve, reject });
      send(JSON.stringify({ name, id, given: pack(given) }));
    });
};
const settle = ({ id, value, error }) => {
  const { waiting } = globalThis.__everytest;
  const { resolve, reject } = waiting.get(id) ?? {};
  waiting.delete(id);
  if (error) reject?.(unpack(error));
  else resolve?.(unpack(value));
};
const withValues = (fn) => `(given) => { const pack = ${pack}; const unpack = ${unpack}; return (${fn})(given); }`;

/** The functions that a page, or every page of a context, can call. */
export class Exposed {
  #known = new Map();
  /** Answers with the script that puts it into a page. `isBinding` ones hear first where they were called. */
  add(name, run, { handle } = {}, isBinding, others) {
    if (handle) throw new Error('exposeBinding() with a handle is not supported by EveryTest yet');
    if ([this, ...others].some((exposed) => exposed.#known.has(name))) throw new Error(`Function "${name}" has been already registered`);
    // Whatever it remembers would be missing when the test goes on without its first steps.
    if (current.journal) current.journal.cannotRepeat = true;
    this.#known.set(name, { run, isBinding });
    return this.#script(name);
  }
  get scripts() {
    return [...this.#known.keys()].map((name) => this.#script(name));
  }
  #script(name) {
    return `(${withValues(install)})(${JSON.stringify(name)});`;
  }
  find(name) {
    return this.#known.get(name);
  }
}

/** Answers a call that a page made. */
export async function answer(page, { payload, context, frame }, owners) {
  const { name, id, given } = JSON.parse(payload);
  const known = owners.map((exposed) => exposed.find(name)).find(Boolean);
  if (!known) return;
  const reply = { id };
  try {
    const source = known.isBinding ? [{ page: page._api, context: page.context(), frame: page._frame(frame) }] : [];
    reply.value = pack(await known.run(...source, ...unpack(given)));
  } catch (error) {
    reply.error = pack(error);
  }
  // A page that is gone needs no answer.
  await page._ask('answer_call', { context, function: withValues(settle), argument: reply }).catch(() => {});
}
