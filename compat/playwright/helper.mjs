// Runs the parts of a project that EveryTest cannot translate, for tests that run outside of Node.
// Both sides have the lists and objects that go from one to the other, and tell each other what they change in them.
// Everything else stays here, and the test holds a reference to it.
import { createConnection } from 'node:net';
import { openSync, readSync, writeSync } from 'node:fs';
import { createRequire, isBuiltin, registerHooks } from 'node:module';
import { StringDecoder } from 'node:string_decoder';
import { dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { types } from 'node:util';
import { getHeapStatistics, setFlagsFromString } from 'node:v8';
import { runInNewContext, runInThisContext } from 'node:vm';
import { MessageChannel, receiveMessageOnPort, Worker } from 'node:worker_threads';
import { elementRuntime } from './loader.mjs';

// With its fixed limit of 64 MB outside the heap, V8 goes through all of a large heap again for every two pictures. A
// Node before 24 does not know the setting and prints an error.
const collect = Number(process.versions.node.split('.')[0]) >= 24 ? collector() : null;
const MOST_OUTSIDE = 512 << 20;
let leastOutside = 0;

function collector() {
  setFlagsFromString('--external-memory-accounted-in-global-limit');
  setFlagsFromString('--expose-gc');
  const collect = runInNewContext('gc');
  setFlagsFromString('--no-expose-gc');
  return collect;
}

/** The setting alone lets gigabytes of pictures pile up. */
function collectPictures() {
  if (!collect) return;
  const outside = getHeapStatistics().external_memory;
  leastOutside = Math.min(leastOutside, outside);
  if (outside - leastOutside < MOST_OUTSIDE) return;
  collect();
  leastOutside = getHeapStatistics().external_memory;
}

const FROM = 'everytest-from:';

// `everytest-from:<importer>|<specifier>` is what an import of the specifier in that file leads to.
registerHooks({
  resolve(specifier, context, next) {
    if (!specifier.startsWith(FROM)) return next(specifier, context);
    const [importer, wanted] = specifier.slice(FROM.length).split('|').map(decodeURIComponent);
    return next(wanted, { ...context, parentURL: importer });
  },
});

const things = new Map();
const names = new WeakMap();
let nextName = 1;

function keep(thing) {
  let name = names.get(thing);
  if (!name) {
    name = nextName++;
    names.set(thing, name);
  }
  things.set(name, thing);
  return name;
}

// A proxy can answer to any name, so it has to say that this one is there.
const isThenable = (value) => !(types.isProxy(value) && !('then' in value)) && typeof value?.then === 'function';

function describe(thing) {
  // All numbers of a picture are a text of a hundred megabytes, which a test hardly ever looks at.
  if (ArrayBuffer.isView(thing) && thing.length > 10_000) return `[${thing.constructor.name} of ${thing.length}]`;
  try {
    return String(thing);
  } catch {
    return '[object]';
  }
}

/** How often the other side was told of each thing: it may let go of one while it is told of it again. */
const told = new Map();

function tell(thing) {
  const id = keep(thing);
  told.set(id, (told.get(id) ?? 0) + 1);
  return id;
}

/** A `Buffer` of more bytes is only sent when someone looks into it. */
const LARGE = 65_536;

/** The functions of tests that ran here, by their code. */
const counting = new Map();

/** What the other side knows of each `Buffer` that both have. */
const buffers = new Map();

function letGo([id, times]) {
  const left = told.get(id) - times;
  told.set(id, left);
  if (left > 0) return;
  things.delete(id);
  told.delete(id);
  buffers.delete(id);
  shared.delete(id);
}

const reference = (thing) => ({
  $: 'ref', id: tell(thing), callable: typeof thing === 'function', thenable: isThenable(thing), error: thing instanceof Error,
  kind: thing.constructor?.name ?? 'Object', text: typeof thing === 'function' ? 'function' : describe(thing),
  ...(isDecimal(thing) && Number.isFinite(Number(thing)) && { number: Number(thing) }),
});

/** Of decimal.js, as database clients give them out. They never change, so their number is told once. */
const isDecimal = (thing) => typeof thing === 'object' && !types.isProxy(thing) && thing.toStringTag === '[object Decimal]';

const isPlain = (value) => [Object.prototype, null].includes(Object.getPrototypeOf(value)) || Object.prototype.toString.call(value) === '[object Module]';

// --- elements, which are plain data on the other side ---

const isElement = (value) => '$$typeof' in value && 'props' in value;

/** What makes elements for the files that use a library, once there is one. */
let elements = null;

function findElements(directory) {
  const url = elementRuntime(directory);
  if (!url.href.startsWith(new URL('.', import.meta.url).href)) elements ??= createRequire(import.meta.url)(fileURLToPath(url));
}

const withoutMaker = ({ type, props, key }) => ({
  __pw_type: 'jsx', type: type === elements?.Fragment ? { __pw_jsx_fragment: true } : type, props, key: key ?? undefined,
});

/** Turns plain data into an element again. */
function withMaker(object) {
  if (object.__pw_type !== 'jsx' || !elements) return object;
  const { type, props, key } = object;
  const make = Array.isArray(props.children) ? elements.jsxs : elements.jsx;
  return make(type?.__pw_jsx_fragment ? elements.Fragment : type, props, key);
}

/** Whether what it holds is only known once it is asked for, or it has methods, which know more than a copy would. */
const isMadeUp = (value) =>
  types.isProxy(value) && (Reflect.ownKeys(value).length === 0 || Object.keys(value).some((name) => typeof value[name] === 'function'));

/** Whether its functions work on something that a copy would not have: `{ get data() {…}, set(name, value) {…} }`. */
function hidesState(value) {
  const names = Object.keys(value);
  if (!names.some((name) => typeof value[name] === 'function')) return false;
  return names.some((name) => Object.getOwnPropertyDescriptor(value, name).get);
}

/** Whether a list or an object says by what it holds all that there is to know of it. */
const isData = (item, origin) =>
  !isThenable(item) && (Array.isArray(item) || (isPlain(item) && !isMadeUp(item) && (origin !== 'answer' || !hidesState(item))));

/**
 * `origin` is `answer`, or `module` and `library` for what those export: compiled ones have getters for everything.
 * With `seen`, lists and objects are copied instead of shared.
 */
function pack(item, origin = 'answer', seen = null) {
  if (item === undefined || typeof item === 'symbol') return { $: 'undefined' };
  if (typeof item === 'bigint') return { $: 'bigint', value: String(item) };
  if (typeof item === 'number' && (!Number.isFinite(item) || Object.is(item, -0))) return { $: 'number', value: Object.is(item, -0) ? '-0' : String(item) };
  if (typeof item === 'function') return ofTheTest.has(item) ? { $: 'callback', id: ofTheTest.get(item) } : reference(item);
  if (typeof item !== 'object' || item === null) return item;
  if (!seen && shared.has(names.get(item))) return { $: 'shared', id: tell(item) };
  if (item instanceof RegExp) return { $: 'regexp', source: item.source, flags: item.flags };
  if (Buffer.isBuffer(item)) {
    const id = tell(item);
    if (item.length > LARGE) return { $: 'bytes', id, length: item.length };
    buffers.set(id, Buffer.from(item));
    return { $: 'bytes', id, value: item.toString('base64') };
  }
  if (item instanceof Date) return seen ? { $: 'date', value: item.getTime() } : share(item, 'date', origin);
  if (item instanceof URL) return seen ? { $: 'url', value: item.href } : share(item, 'url', origin);
  if (seen?.has(item)) return { $: 'seen', id: seen.get(item) };
  const isList = Array.isArray(item);
  // An element is made anew on the other side, and never changes.
  if (!isList && isElement(item)) return copy(withoutMaker(item), seen ?? new Map());
  if (!isData(item, origin)) return reference(item);
  return seen ? copy(item, seen) : share(item, isList ? 'array' : 'object', origin);
}

function copy(item, seen = new Map()) {
  const id = seen.size;
  seen.set(item, id);
  if (Array.isArray(item)) return { $: 'array', id, items: item.map((one) => pack(one, 'answer', seen)) };
  return { $: 'object', id, entries: Object.keys(item).map((name) => [name, pack(item[name], 'answer', seen)]) };
}

/** A list that was only made to answer with. */
const listOf = (items) => ({ $: 'array', items: items.map((item) => pack(item)) });

/** The functions of the test, by their number there, and their numbers. */
const functions = new Map();
const ofTheTest = new WeakMap();

function functionOf(packed) {
  if (!functions.has(packed.id)) {
    const { call } = { call(...given) { return callBack(packed, this, given); } };
    functions.set(packed.id, call);
    ofTheTest.set(call, packed.id);
  }
  return functions.get(packed.id);
}

function unpack(packed) {
  const seen = [];
  const visit = (item) => {
    if (typeof item !== 'object' || item === null) return item;
    switch (item.$) {
      case 'number': return Number(item.value);
      case 'bigint': return BigInt(item.value);
      case 'date': return new Date(item.value);
      case 'regexp': return new RegExp(item.source, item.flags);
      case 'error': return Object.assign(new Error(item.message), { name: item.name });
      case 'ref': return things.get(item.id);
      case 'shared': return shared.get(item.id).value;
      case 'callback': return functionOf(item);
      case 'bytes': {
        const buffer = Buffer.from(item.value, 'base64');
        names.set(buffer, item.id);
        buffers.set(tell(buffer), Buffer.from(buffer));
        return buffer;
      }
      case 'memory': return Uint8Array.from(Buffer.from(item.value, 'base64')).buffer;
      case 'url': return new URL(item.value);
      case 'set': return new Set(item.items.map(visit));
      case 'map': return new Map(item.items.map(visit));
      case 'seen': return seen[item.id];
      case 'array': {
        const list = [];
        seen.push(list);
        for (const one of item.items) list.push(visit(one));
        return list;
      }
      case 'object': {
        const object = {};
        seen.push(object);
        for (const [name, one] of item.entries) object[name] = visit(one);
        return withMaker(object);
      }
      default: return undefined;
    }
  };
  return visit(packed);
}

/** Lists, objects and the like that both sides have, with what the other side knows of them. */
const shared = new Map();

/** Those of them that the other side has yet to hear of. */
let fresh = [];

function share(value, kind, origin) {
  const id = tell(value);
  const entry = { id, value, kind, origin, parts: null, fleeting: '' };
  shared.set(id, entry);
  fresh.push(entry);
  return { $: 'shared', id };
}

/** What a module exports. What holds something twice is a library rather than data, such as `posix` of node:path. */
function exported(value, origin) {
  const seen = new Set();
  const holdsTwice = (item) => {
    if (typeof item !== 'object' || item === null || Buffer.isBuffer(item)) return false;
    if (!Array.isArray(item) && (isElement(item) || !isData(item, origin))) return false;
    if (seen.has(item)) return true;
    seen.add(item);
    return Object.keys(item).some((name) => holdsTwice(item[name]));
  };
  return holdsTwice(value) ? reference(value) : pack(value, origin);
}

/** All that it consists of: items, or each name and what it has by it. */
function partsOf({ value, kind }) {
  switch (kind) {
    case 'array': return Array.from(value);
    case 'set': return [...value];
    case 'map': return [...value].flat();
    case 'date': return [value.getTime()];
    case 'url': return [value.href];
    default: return Object.keys(value).flatMap((name) => [name, value[name]]);
  }
}

/** Whether it still consists of the same. This runs for each of them with every message. */
function isAsKnown(entry) {
  const { value, kind, parts } = entry;
  if (kind === 'array') {
    if (value.length !== parts.length) return false;
    for (let at = 0; at < parts.length; at++) if (!Object.is(value[at], parts[at])) return false;
    return true;
  }
  if (kind === 'object') {
    const names = Object.keys(value);
    if (names.length * 2 !== parts.length) return false;
    for (let at = 0; at < names.length; at++) {
      if (names[at] !== parts[at * 2] || !Object.is(value[names[at]], parts[at * 2 + 1])) return false;
    }
    return true;
  }
  const now = partsOf(entry);
  return now.length === parts.length && now.every((part, at) => Object.is(part, parts[at]));
}

/** What the other side has to know of it now, or nothing if that is what it knows. */
function contentOf(entry) {
  const { value, kind, origin, parts: before } = entry;
  const parts = partsOf(entry);
  entry.parts = parts;
  if (kind === 'date' || kind === 'url') return { $: kind, value: pack(parts[0]) };
  if (kind === 'map' || kind === 'set') return { $: kind, items: parts.map((part) => pack(part)) };
  const names = kind === 'array' ? [...parts.keys()] : Object.keys(value);
  const now = kind === 'array' ? parts : names.map((_, at) => parts[at * 2 + 1]);
  // A getter may make a new object whenever it is asked, which is no change as long as it holds the same.
  const fleeting = new Map();
  now.forEach((part, at) => {
    if (typeof part === 'object' && part !== null && !Object.is(value[names[at]], part)) fleeting.set(at, pack(part, origin, new Map()));
  });
  const text = fleeting.size ? JSON.stringify([...fleeting]) : '';
  const isSame = text === entry.fleeting;
  entry.fleeting = text;
  const packed = (part, at) => fleeting.get(at) ?? pack(part, origin);
  if (kind === 'array') {
    const isKnown = before?.length === parts.length && now.every((part, at) => Object.is(part, before[at]) || (isSame && fleeting.has(at)));
    return isKnown ? null : { $: kind, items: now.map(packed) };
  }
  if (!before) return { $: kind, entries: names.map((name, at) => [name, packed(now[at], at)]) };
  const known = new Map();
  for (let at = 0; at < before.length; at += 2) known.set(before[at], before[at + 1]);
  const entries = [];
  names.forEach((name, at) => {
    const isKnown = known.has(name) && (Object.is(known.get(name), now[at]) || (isSame && fleeting.has(at)));
    if (!isKnown) entries.push([name, packed(now[at], at)]);
  });
  const isInOrder = names.length === known.size && names.every((name, at) => name === before[at * 2]);
  return entries.length === 0 && isInOrder ? null : { $: kind, names, entries };
}

/** What the other side does not know yet of all that both have. */
function news() {
  const contents = [];
  for (const entry of shared.values()) {
    if (!entry.parts || isAsKnown(entry)) continue;
    const content = contentOf(entry);
    if (content) contents.push([entry.id, content]);
  }
  for (const entry of fresh) contents.push([entry.id, contentOf(entry), entry.origin === 'library']); // may find more of them
  fresh = [];
  const written = [];
  for (const [id, last] of buffers) {
    const buffer = things.get(id);
    if (buffer.equals(last)) continue;
    if (buffer.length > LARGE) {
      buffers.delete(id);
      written.push([id, null]);
      continue;
    }
    buffer.copy(last);
    written.push([id, buffer.toString('base64')]);
  }
  return { shared: contents.length ? contents : undefined, buffers: written.length ? written : undefined, env: environmentChanges() };
}

const EMPTY = { array: () => [], object: () => ({}), map: () => new Map(), set: () => new Set(), date: () => new Date(0), url: () => new URL('http://localhost') };

/** Takes over what the other side says of what both have. */
function learn(contents) {
  // They may hold each other.
  for (const [id, { $: kind }] of contents) {
    if (shared.has(id)) continue;
    const value = EMPTY[kind]();
    names.set(value, id);
    things.set(id, value);
    told.set(id, 0);
    shared.set(id, { id, value, kind, origin: 'answer', parts: null, fleeting: '' });
  }
  for (const [id, content] of contents) {
    const entry = shared.get(id);
    write(entry.value, content);
    entry.parts = partsOf(entry);
  }
}

function write(value, { $: kind, value: whole, items, names: wanted, entries }) {
  if (kind === 'date') return value.setTime(unpack(whole));
  if (kind === 'url') return (value.href = whole);
  if (kind === 'object') {
    if (wanted) {
      const kept = new Set(wanted);
      for (const name of Object.keys(value)) if (!kept.has(name)) delete value[name];
    }
    for (const [name, one] of entries) value[name] = unpack(one);
    if (!wanted || Object.keys(value).every((name, at) => name === wanted[at])) return;
    for (const name of wanted) {
      const property = Object.getOwnPropertyDescriptor(value, name);
      delete value[name];
      Object.defineProperty(value, name, property);
    }
    return;
  }
  const fresh = items.map(unpack);
  if (kind === 'array') {
    value.length = 0;
    for (const item of fresh) value.push(item);
    return;
  }
  value.clear();
  if (kind === 'set') for (const item of fresh) value.add(item);
  else for (let at = 0; at < fresh.length; at += 2) value.set(fresh[at], fresh[at + 1]);
}

let environment = { ...process.env };

function environmentChanges() {
  const changed = [];
  for (const name of new Set([...Object.keys(environment), ...Object.keys(process.env)])) {
    if (environment[name] !== process.env[name]) changed.push([name, process.env[name] ?? null]);
  }
  if (changed.length) environment = { ...process.env };
  return changed;
}

function applyEnvironment(changed) {
  if (changed.length === 0) return; // to read all of it takes longer than most questions
  for (const [name, value] of changed) {
    if (value === null) delete process.env[name];
    else process.env[name] = value;
  }
  environment = { ...process.env };
}

async function load({ from, specifier, names: wanted }) {
  findElements(dirname(from));
  const key = `${FROM}${encodeURIComponent(pathToFileURL(from).href)}|${encodeURIComponent(specifier)}`;
  const module = await import(key);
  if (globalThis[Symbol.for('everytest.playwright')]) return { refused: `${specifier}, which uses Playwright itself` };
  // What a module that is no ES module exports is all in its default export, too.
  const isWanted = (name) => !wanted || wanted.includes(name);
  const names = Object.keys(module).filter((name) => name !== 'module.exports' && isWanted(name));
  const origin = isBuiltin(specifier) ? 'library' : 'module';
  const entries = names.map((name) => [name, exported(module[name], origin)]);
  // and `require` answers just that
  const isCommon = 'module.exports' in module || isBuiltin(specifier);
  const whole = Object(module['module.exports'] ?? module.default);
  // Node cannot see every name before the module runs.
  if (isCommon) for (const name of wanted ?? []) if (!(name in module) && name in whole) entries.push([name, exported(whole[name], origin)]);
  if (isCommon && isWanted('module.exports')) entries.push(['module.exports', exported(module['module.exports'] ?? module.default, origin)]);
  return { ok: { $: 'object', id: 0, entries } };
}

/** The class of the test that an object is being made of. */
let making;

const operations = {
  load,
  // All that changed here comes with the answer.
  sync: () => ({ ok: null }),
  global: ({ name }) => ({ ok: reference(globalThis[name]) }),
  get: ({ id, name }) => ({ ok: pack(things.get(id)[name]) }),
  content({ id }) {
    buffers.set(id, Buffer.from(things.get(id)));
    return { ok: things.get(id).toString('base64') };
  },
  // Some numbers of an array at once, after how many it has.
  part({ id, from, count }) {
    const thing = things.get(id);
    const items = thing.subarray(from, from + count);
    const isOfBytes = items instanceof Uint8Array || items instanceof Uint8ClampedArray;
    return { ok: listOf([thing.length, ...(isOfBytes ? [Buffer.from(items.buffer, items.byteOffset, items.length).toString('base64')] : items)]) };
  },
  // A function that only looks at what it is given. Where it fails, the other side finds out by itself.
  count({ code, args }) {
    try {
      if (!counting.has(code)) counting.set(code, runInThisContext(`'use strict'; (${code}\n)`));
      const result = counting.get(code)(...args.map(unpack));
      return { ok: Object(result) === result ? null : listOf([result]) };
    } catch {
      return { ok: null };
    }
  },
  set({ id, name, value }) {
    things.get(id)[name] = unpack(value);
    return { ok: null };
  },
  // What comes little by little is asked for step by step.
  list({ id }) {
    const thing = things.get(id);
    const steps = thing[Symbol.asyncIterator]?.();
    return { ok: steps ? reference(steps) : listOf([...thing]) };
  },
  date: ({ time, method, args }) => ({ ok: new Date(time)[method](...args.map((given) => given ?? undefined)) }),
  text: ({ id }) => ({ ok: `${things.get(id)}` }),
  number: ({ id }) => ({ ok: pack(Number(things.get(id))) }),
  made: ({ id, by }) => ({ ok: pack(things.get(id) instanceof (by.name ? globalThis[by.name] : things.get(by.id))) }),
  async form({ id, name }) {
    const form = things.get(id);
    if (!(form instanceof FormData)) return { refused: 'sending of something that lives in Node' };
    if (name === 'form') {
      const fields = new URLSearchParams([...form].map(([key, value]) => [key, String(value)]));
      return { ok: copy({ type: 'application/x-www-form-urlencoded', body: Buffer.from(String(fields)) }) };
    }
    const encoded = new Response(form);
    return { ok: copy({ type: encoded.headers.get('content-type'), body: Buffer.from(await encoded.arrayBuffer()) }) };
  },
  wait: async ({ id }) => ({ ok: pack(await things.get(id)) }),
  // A class of the test that extends one from here. Its constructor is there, so only the test makes objects of it.
  extend({ id, name, members }) {
    const { [name]: made } = {
      [name]: class extends things.get(id) {
        constructor(...given) {
          if (making !== new.target) throw new Error(`${name} is a class of the test, and a helper cannot make objects of it`);
          super(...given);
        }
      },
    };
    for (const [member, kind, packed] of members) {
      const before = kind === 'value' ? { writable: true } : Object.getOwnPropertyDescriptor(made.prototype, member);
      Object.defineProperty(made.prototype, member, { ...before, [kind]: unpack(packed), configurable: true });
    }
    return { ok: reference(made) };
  },
  make({ id, args }) {
    const before = making;
    making = things.get(id);
    try {
      return { ok: reference(new making(...args.map(unpack))) };
    } finally {
      making = before;
    }
  },
  /** A field that the test gives an object. What is kept there cannot be read or changed here, other than a function. */
  field({ id, name, value, is_new, is_kept }) {
    const thing = things.get(id);
    let holder = thing;
    while (holder && !Object.hasOwn(holder, name)) holder = Object.getPrototypeOf(holder);
    if (!is_new && holder && holder !== thing && Object.getOwnPropertyDescriptor(holder, name).set) return { refused: `giving the setter ${name} in Node something of the test` };
    const refuse = () => {
      throw new Error(`${name} is kept by the test, where a helper cannot reach it`);
    };
    const content = value ? { value: unpack(value), writable: !is_kept } : { get: refuse, set: refuse };
    Object.defineProperty(thing, name, { ...content, configurable: true, enumerable: true });
    return { ok: null };
  },
  call({ id, above, name, args, is_new, awaited }) {
    const thing = things.get(id);
    const given = args.map(unpack);
    if (is_new) return { ok: pack(new thing(...given)) };
    if (above) return { ok: pack(Object.getPrototypeOf(things.get(above).prototype)[name].apply(thing, given)) };
    const result = name === null ? thing(...given) : thing[name](...given);
    if (!awaited && result instanceof Promise) result.catch(() => {}); // whoever waits for it hears of it
    return awaited && isThenable(result) ? Promise.resolve(result).then((value) => ({ ok: pack(value) })) : { ok: pack(result) };
  },
};

const pendingCallbacks = new Map();
let nextCallback = 1;
/** How many functions of the test are being waited for right here. */
let awaited = 0;

/**
 * Calls a function of the test. A library that expects its answer right away gets it right away, unless the function
 * does something that takes time: then there is a promise, as there is for an async function.
 */
function callBack({ id, is_async, has_this }, self, given) {
  const call = nextCallback++;
  const pending = {};
  const answer = new Promise((resolve, reject) => Object.assign(pending, { resolve, reject }));
  pendingCallbacks.set(call, pending);
  send({ callback: { call, id, is_async, this: has_this ? pack(self) : undefined, args: given.map((item) => pack(item)) }, ...news() });
  if (is_async) return answer;
  awaited += 1;
  waitHereFor(pending);
  awaited -= 1;
  if (!pending.outcome) return answer;
  answer.catch(() => {}); // it is thrown instead
  if (pending.outcome.error) throw pending.outcome.error;
  return pending.outcome.value;
}

/** Does what the socket may not be ready for, without going back to the event loop. */
function asSoonAsPossible(work) {
  for (;;) {
    try {
      return work();
    } catch (error) {
      if (error.code !== 'EAGAIN') throw error;
      Atomics.wait(pause, 0, 0, 0.02);
    }
  }
}

const pause = new Int32Array(new SharedArrayBuffer(4));
let waits = 0;
/** Whether something was begun that only goes on once nobody waits. */
let isHeldUp = false;

/** Reads messages without going back to the event loop, until the callback is answered or known to take longer. */
function waitHereFor(pending) {
  waits += 1;
  while (!pending.outcome && !pending.is_later && !isHeldUp) {
    if (inbox.length > 0) {
      receive(inbox.shift());
      continue;
    }
    const bytes = engine.read();
    if (!bytes) process.exit(0);
    take(bytes);
  }
  waits -= 1;
  if (waits > 0) return;
  isHeldUp = false;
  if (inbox.length > 0) setImmediate(receiveAll); // read along with the last message, so no more data may come
}

let stillness = {};

/**
 * Lets nothing happen until the test waits for something. Its next lines may listen for an event that would otherwise
 * be over by then, as in `server.kill(); server.once('exit', …)`.
 */
function standStill() {
  if (waits > 0) return;
  stillness = {};
  waitHereFor(stillness);
}

const failure = (error) =>
  error instanceof Error
    ? { name: error.name, message: error.message, stack: error.stack ?? '' }
    : { name: 'Error', message: typeof error === 'string' ? error : JSON.stringify(error) ?? String(error), stack: '' };

/** What is sent has to arrive even if nobody goes back to the event loop. */
function send(message) {
  const bytes = Buffer.from(`${JSON.stringify(message)}\n`);
  for (let sent = 0; sent < bytes.length; ) {
    const from = sent;
    sent += asSoonAsPossible(() => writeSync(engine.fd, bytes, from));
  }
}

function answered({ call, ok, error, is_later }) {
  const pending = pendingCallbacks.get(call);
  if (is_later) {
    pending.is_later = true;
    return;
  }
  pendingCallbacks.delete(call);
  if (error) {
    const thrown = Object.assign(new Error(error.message), { name: error.name });
    pending.outcome = { error: thrown };
    pending.reject(thrown);
  } else {
    const value = unpack(ok);
    pending.outcome = { value };
    pending.resolve(value);
  }
}

function receive(message) {
  try {
    learn(message.shared ?? []);
  } catch (error) {
    send({ fault: failure(error) }); // such as one that is frozen here
  }
  applyEnvironment(message.env ?? []);
  message.dropped?.forEach(letGo);
  if (message.drop) return message.drop.forEach(letGo);
  if (message.answer) return answered(message.answer);
  if (message.go_on) {
    stillness.is_later = true;
    return;
  }
  const reply = (outcome) => {
    send({ reply: message.call, stands_still: awaited === 0, ...outcome, ...news() });
    standStill();
    collectPictures();
  };
  const fail = (error) => reply({ error: failure(error) });
  try {
    const outcome = operations[message.op](message);
    if (!(outcome instanceof Promise)) return reply(outcome);
    isHeldUp = waits > 0;
    outcome.then(reply).catch(fail);
  } catch (error) {
    fail(error);
  }
}

process.on('uncaughtException', (error) => send({ fault: failure(error) }));

const inbox = [];
const decoder = new StringDecoder('utf8');
let rest = '';

function take(bytes) {
  // Only what is new is searched: a picture comes in thousands of parts.
  const lines = decoder.write(bytes).split('\n');
  lines[0] = rest + lines[0];
  rest = lines.pop();
  inbox.push(...lines.map((line) => JSON.parse(line)));
}

function receiveAll() {
  while (inbox.length > 0) receive(inbox.shift());
}

function hear(bytes) {
  // Without the test there is nothing left to do.
  if (!bytes) process.exit(0);
  take(bytes);
  receiveAll();
}

/** A socket that can also be read without going back to the event loop. */
function overSocket(path) {
  const socket = createConnection(path);
  const chunk = Buffer.alloc(1 << 16);
  socket.on('data', hear);
  socket.on('close', () => hear(null));
  return {
    get fd() {
      return socket._handle.fd;
    },
    read() {
      const size = asSoonAsPossible(() => readSync(socket._handle.fd, chunk));
      return size > 0 ? chunk.subarray(0, size) : null;
    },
  };
}

/**
 * The sockets of Node have no descriptor on Windows, and a pipe that is read cannot be written to meanwhile. So there
 * is one for each direction, and a thread that does nothing but read.
 */
function overPipes(path) {
  const { port1: messages, port2: port } = new MessageChannel();
  const arrived = new Int32Array(new SharedArrayBuffer(4));
  const read = `
    const { openSync, readSync } = require('node:fs');
    const { path, port, arrived } = require('node:worker_threads').workerData;
    const pipe = openSync(path, 'r+');
    const chunk = new Uint8Array(1 << 16);
    for (let size = 1; size > 0; ) {
      try { size = readSync(pipe, chunk); } catch { size = 0; }
      port.postMessage(size > 0 ? chunk.slice(0, size) : null);
      Atomics.add(arrived, 0, 1);
      Atomics.notify(arrived, 0);
    }`;
  new Worker(read, { eval: true, env: {}, execArgv: [], workerData: { path: `${path}-back`, port, arrived }, transferList: [port] });
  messages.on('message', hear);
  // Node would wait for the thread, which waits for us.
  process.reallyExit = () => process.kill(process.pid, 'SIGKILL');
  return {
    fd: openSync(path, 'r+'),
    read() {
      for (;;) {
        const seen = Atomics.load(arrived, 0);
        const received = receiveMessageOnPort(messages);
        if (received) return received.message;
        Atomics.wait(arrived, 0, seen);
      }
    },
  };
}

const engine = (process.platform === 'win32' ? overPipes : overSocket)(process.argv[2]);
