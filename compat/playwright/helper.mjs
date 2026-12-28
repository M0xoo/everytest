// Runs the parts of a project that EveryTest cannot translate, for tests that run outside of Node.
// Data travels as a copy; everything else stays here, and the test holds a reference to it.
import { createConnection } from 'node:net';
import { registerHooks } from 'node:module';
import { pathToFileURL } from 'node:url';
import './loader.mjs';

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

const isThenable = (value) => typeof value?.then === 'function';

function describe(thing) {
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

function letGo([id, times]) {
  const left = told.get(id) - times;
  told.set(id, left);
  if (left > 0 || shared.has(id)) return;
  things.delete(id);
  told.delete(id);
}

const reference = (thing) => ({
  $: 'ref', id: tell(thing), callable: typeof thing === 'function', thenable: isThenable(thing),
  kind: thing.constructor?.name ?? 'Object', text: typeof thing === 'function' ? 'function' : describe(thing),
});

const isPlain = (value) => [Object.prototype, null].includes(Object.getPrototypeOf(value)) || Object.prototype.toString.call(value) === '[object Module]';

function pack(value) {
  const seen = new Map();
  const visit = (item) => {
    if (item === undefined || typeof item === 'symbol') return { $: 'undefined' };
    if (typeof item === 'bigint') return { $: 'bigint', value: String(item) };
    if (typeof item === 'number' && (!Number.isFinite(item) || Object.is(item, -0))) return { $: 'number', value: Object.is(item, -0) ? '-0' : String(item) };
    if (typeof item === 'function') return reference(item);
    if (typeof item !== 'object' || item === null) return item;
    if (seen.has(item)) return { $: 'seen', id: seen.get(item) };
    if (item instanceof Date) return { $: 'date', value: item.getTime() };
    if (item instanceof RegExp) return { $: 'regexp', source: item.source, flags: item.flags };
    if (Buffer.isBuffer(item)) return { $: 'bytes', value: item.toString('base64') };
    if (item instanceof URL) return { $: 'url', value: item.href };
    const isList = Array.isArray(item);
    if (isThenable(item) || !(isList || isPlain(item))) return reference(item);
    const id = seen.size;
    seen.set(item, id);
    if (isList) return { $: 'array', id, items: item.map(visit) };
    return { $: 'object', id, entries: Object.keys(item).map((name) => [name, visit(item[name])]) };
  };
  return visit(value);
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
      case 'callback': return (...given) => callBack(item.id, given);
      case 'bytes': return Buffer.from(item.value, 'base64');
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
        return object;
      }
      default: return undefined;
    }
  };
  return visit(packed);
}

/** Lists and objects that modules export: either side may change them, and the other has to notice. */
const shared = new Map();

function share(value) {
  if (typeof value !== 'object' || value === null || isThenable(value)) return pack(value);
  const packed = pack(value);
  if (packed.$ !== 'array' && packed.$ !== 'object') return packed;
  // What holds itself is a library rather than data, such as `posix` of node:path.
  if (JSON.stringify(packed).includes('{"$":"seen"')) return reference(value);
  const id = keep(value);
  if (!shared.has(id)) shared.set(id, { value, last: JSON.stringify(packed) });
  return { $: 'shared', id, value: packed };
}

function changes() {
  const changed = [];
  for (const [id, entry] of shared) {
    const packed = pack(entry.value);
    const now = JSON.stringify(packed);
    if (now === entry.last) continue;
    entry.last = now;
    changed.push([id, packed]);
  }
  return changed;
}

function applyChanges(changed) {
  for (const [id, packed] of changed) {
    const entry = shared.get(id);
    const fresh = unpack(packed);
    if (Array.isArray(entry.value)) entry.value.splice(0, entry.value.length, ...fresh);
    else {
      for (const name of Object.keys(entry.value)) if (!(name in fresh)) delete entry.value[name];
      Object.assign(entry.value, fresh);
    }
    entry.last = JSON.stringify(pack(entry.value));
  }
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
  for (const [name, value] of changed) {
    if (value === null) delete process.env[name];
    else process.env[name] = value;
  }
  environment = { ...process.env };
}

async function load({ from, specifier }) {
  const key = `${FROM}${encodeURIComponent(pathToFileURL(from).href)}|${encodeURIComponent(specifier)}`;
  const module = await import(key);
  if (globalThis[Symbol.for('everytest.playwright')]) return { refused: `${specifier}, which uses Playwright itself` };
  // What a module that is no ES module exports is all in its default export, too.
  const names = Object.keys(module).filter((name) => name !== 'module.exports');
  return { ok: { $: 'object', id: 0, entries: names.map((name) => [name, share(module[name])]) } };
}

const operations = {
  load,
  global: ({ name }) => ({ ok: reference(globalThis[name]) }),
  get: ({ id, name }) => ({ ok: pack(things.get(id)[name]) }),
  set({ id, name, value }) {
    things.get(id)[name] = unpack(value);
    return { ok: null };
  },
  list: ({ id }) => ({ ok: pack([...things.get(id)]) }),
  date: ({ time, method, args }) => ({ ok: new Date(time)[method](...args.map((given) => given ?? undefined)) }),
  text: ({ id }) => ({ ok: `${things.get(id)}` }),
  wait: async ({ id }) => ({ ok: pack(await things.get(id)) }),
  async call({ id, name, args, is_new, awaited }) {
    const thing = things.get(id);
    const given = args.map(unpack);
    if (is_new) return { ok: pack(new thing(...given)) };
    const result = name === null ? thing(...given) : thing[name](...given);
    if (!awaited && result instanceof Promise) result.catch(() => {}); // whoever waits for it hears of it
    return { ok: pack(awaited ? await result : result) };
  },
};

const pendingCallbacks = new Map();
let nextCallback = 1;

function callBack(id, given) {
  const call = nextCallback++;
  return new Promise((resolve, reject) => {
    pendingCallbacks.set(call, { resolve, reject });
    send({ callback: { call, id, args: given.map((item) => pack(item)) }, shared: changes(), env: environmentChanges() });
  });
}

const failure = (error) =>
  error instanceof Error
    ? { name: error.name, message: error.message, stack: error.stack ?? '' }
    : { name: 'Error', message: typeof error === 'string' ? error : JSON.stringify(error) ?? String(error), stack: '' };

let writing;
const send = (message) => writing.write(`${JSON.stringify(message)}\n`);

async function receive(message) {
  applyChanges(message.shared ?? []);
  applyEnvironment(message.env ?? []);
  if (message.drop) return message.drop.forEach(letGo);
  if (message.answer) {
    const { call, ok, error } = message.answer;
    const pending = pendingCallbacks.get(call);
    pendingCallbacks.delete(call);
    if (error) pending.reject(Object.assign(new Error(error.message), { name: error.name }));
    else pending.resolve(unpack(ok));
    return;
  }
  let reply;
  try {
    reply = await operations[message.op](message);
  } catch (error) {
    reply = { error: failure(error) };
  }
  send({ reply: message.call, ...reply, shared: changes(), env: environmentChanges() });
}

process.on('uncaughtException', (error) => send({ fault: failure(error) }));

writing = createConnection(process.argv[2]);
let rest = '';
writing.setEncoding('utf8');
writing.on('data', (chunk) => {
  const lines = (rest + chunk).split('\n');
  rest = lines.pop();
  for (const line of lines) receive(JSON.parse(line));
});
// Without the test there is nothing left to do.
writing.on('close', () => process.exit(0));
