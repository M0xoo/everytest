// What decorators come to, as the language is going to define them. Our compiler writes the calls.
Symbol.metadata ??= Symbol.for('Symbol.metadata');

const WORDS = { method: 'value', get: 'get', set: 'set' };
const KINDS = { method: 'method', get: 'getter', set: 'setter', field: 'field' };

function context(kind, name, isStatic, metadata, initializers) {
  const isPrivate = typeof name === 'string' && name.startsWith('#');
  const access = { has: (object) => name in object, get: (object) => object[name], set: (object, value) => (object[name] = value) };
  const about = { kind: KINDS[kind], name, static: isStatic, private: isPrivate, metadata, addInitializer: (work) => initializers.push(work) };
  return isPrivate ? about : { ...about, access };
}

const replaced = new WeakMap();

/** Decorates the parts of a class and then itself, and answers what its objects need when they begin. */
export function decorate(owner, parts, decorators, name) {
  const metadata = (owner[Symbol.metadata] = Object.create(owner[Symbol.metadata] ?? null));
  const made = { fields: new Map(), initializers: [] };
  const own = [];
  const inOrder = [true, false].flatMap((isField) =>
    [true, false].flatMap((isStatic) => parts.filter((part) => (part[0] === 'field') === isField && part[1] === isStatic)),
  );
  for (const [kind, isStatic, name, decorators] of inOrder) {
    const about = context(kind, name, isStatic, metadata, isStatic ? own : made.initializers);
    if (kind === 'field') {
      made.fields.set(`${isStatic} ${String(name)}`, decorators.reverse().map((decorator) => decorator(undefined, about)).filter(Boolean));
      continue;
    }
    const target = isStatic ? owner : owner.prototype;
    const descriptor = Object.getOwnPropertyDescriptor(target, name);
    const word = WORDS[kind];
    for (const decorator of decorators.reverse()) descriptor[word] = decorator(descriptor[word], about) ?? descriptor[word];
    Object.defineProperty(target, name, descriptor);
  }
  const initializers = [];
  const about = { kind: 'class', name, metadata, addInitializer: (work) => initializers.push(work) };
  const whole = decorators.reverse().reduce((current, decorator) => decorator(current, about) ?? current, owner);
  replaced.set(owner, whole);
  for (const work of own) work.call(owner);
  for (const work of initializers) work.call(whole);
  return made;
}

/** What the decorators of a class made of it. */
export const decorated = (owner) => replaced.get(owner);

export function begin(made, object) {
  for (const work of made.initializers) work.call(object);
}

export function field(made, name, object, value) {
  const changes = made.fields.get(`${typeof object === 'function'} ${String(name)}`) ?? [];
  return changes.reduce((current, change) => change.call(object, current), value);
}
