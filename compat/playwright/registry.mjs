// What test files declare: suites, tests, hooks and fixtures.
import { current, record } from './current.mjs';
import { expect } from './expect.mjs';

export class Suite {
  children = [];
  hooks = { beforeAll: [], beforeEach: [], afterEach: [], afterAll: [] };
  uses = [];
  annotations = [];
  tags = [];
  conditions = [];
  mode = undefined;
  timeout = undefined;
  retries = undefined;
  only = false;

  constructor(title, parent) {
    this.title = title;
    this.parent = parent;
  }
  /** From the file down to this suite. */
  get path() {
    return [...(this.parent?.path ?? []), this];
  }
}

/** Thrown to leave a test that decided to skip itself. */
export class Skipped extends Error {}

const declaring = { suite: null };

/** Runs a file's top level with `suite` collecting what it declares. */
export async function collect(suite, load) {
  declaring.suite = suite;
  try {
    await load();
  } finally {
    declaring.suite = null;
  }
}

function suiteBeingDeclared(what) {
  if (!declaring.suite) throw new Error(`${what} must be called while the test file loads, not inside a test`);
  return declaring.suite;
}

function callerLine() {
  const here = new URL('.', import.meta.url).href;
  const frame = new Error().stack.split('\n').slice(1).find((line) => !line.includes(here));
  const [, line, column] = /:(\d+):(\d+)\)?$/.exec(frame ?? '') ?? [];
  return { line: Number(line ?? 0), column: Number(column ?? 0) };
}

const parseArgs = (args) => {
  const [title, second, third] = args;
  return typeof second === 'function' || second === undefined ? { title, details: {}, body: second } : { title, details: second, body: third };
};

function createTest(layers) {
  const declare = (modifier) => (...args) => {
    const { title, details, body } = parseArgs(args);
    const suite = suiteBeingDeclared('test()');
    suite.children.push({
      kind: 'test', title, tags: [details.tag ?? []].flat(), body, suite, layers, ...callerLine(),
      only: modifier === 'only', annotations: [...(modifier && modifier !== 'only' ? [{ type: modifier }] : []), ...[details.annotation ?? []].flat()],
    });
  };

  const describe = (settings = {}) => (...args) => {
    const { title, details, body } = parseArgs(typeof args[0] === 'function' ? ['', ...args] : args);
    const parent = suiteBeingDeclared('test.describe()');
    const suite = Object.assign(new Suite(title, parent), callerLine(), settings, {
      tags: [details.tag ?? []].flat(), annotations: [...(settings.annotations ?? []), ...[details.annotation ?? []].flat()],
    });
    parent.children.push(suite);
    declaring.suite = suite;
    try {
      body();
    } finally {
      declaring.suite = parent;
    }
  };

  const hook = (name) => (...args) => {
    const body = args.at(-1);
    suiteBeingDeclared(`test.${name}()`).hooks[name].push({ body, layers, title: typeof args[0] === 'string' ? args[0] : `${name} hook` });
  };

  /** `test.skip` and friends: declare a test, mark a suite, or mark the running test. */
  const annotate = (type) => (...args) => {
    if (typeof args[0] === 'string' && (typeof args[1] === 'function' || typeof args[2] === 'function')) return declare(type)(...args);
    const [condition = true, description] = args;
    if (current.test) {
      if (condition) current.test.annotate(type, description);
      return;
    }
    const suite = suiteBeingDeclared(`test.${type}()`);
    if (typeof condition === 'function') suite.conditions.push({ type, condition, description, layers });
    else if (condition) suite.annotations.push({ type, description });
  };

  const test = declare();
  Object.assign(test, {
    only: declare('only'),
    skip: annotate('skip'),
    fixme: annotate('fixme'),
    fail: Object.assign(annotate('fail'), { only: declare('fail') }),
    slow: annotate('slow'),
    describe: Object.assign(describe(), {
      only: describe({ only: true }),
      skip: describe({ annotations: [{ type: 'skip' }] }),
      fixme: describe({ annotations: [{ type: 'fixme' }] }),
      serial: Object.assign(describe({ mode: 'serial' }), { only: describe({ mode: 'serial', only: true }) }),
      parallel: Object.assign(describe({ mode: 'parallel' }), { only: describe({ mode: 'parallel', only: true }) }),
      configure: ({ mode, retries, timeout }) => {
        const suite = suiteBeingDeclared('test.describe.configure()');
        Object.assign(suite, { mode: mode ?? suite.mode, retries: retries ?? suite.retries, timeout: timeout ?? suite.timeout });
      },
    }),
    before: hook('beforeAll'),
    beforeAll: hook('beforeAll'),
    beforeEach: hook('beforeEach'),
    afterEach: hook('afterEach'),
    afterAll: hook('afterAll'),
    use: (fixtures) => suiteBeingDeclared('test.use()').uses.push(fixtures),
    extend: (fixtures) => createTest([...layers, fixtures]),
    step: Object.assign((title, body) => record(title, 'step', () => body({ skip: () => {} })), {
      skip: async () => {},
    }),
    setTimeout: (timeout) => {
      if (current.limit) current.limit(timeout);
      else if (current.test) current.test.setTimeout(timeout);
      else suiteBeingDeclared('test.setTimeout()').timeout = timeout;
    },
    info: () => {
      const info = current.test?.info ?? current.hookInfo;
      if (!info) throw new Error('test.info() can only be called while a test is running');
      return info;
    },
    expect,
  });
  test._layers = layers;
  return test;
}

export const test = createTest([]);
export const mergeTests = (...tests) => createTest([...new Set(tests.flatMap((item) => item._layers))]);
