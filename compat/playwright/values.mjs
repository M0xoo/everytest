// Carries values between the test and the page as JSON, without losing what JSON cannot say.

/** Runs on both sides, so it may use nothing from around it. */
function pack(value, hold) {
  const seen = new Map();
  const visit = (item) => {
    const held = hold?.(item);
    if (held) return held;
    if (item === undefined || typeof item === 'function' || typeof item === 'symbol') return { $: 'undefined' };
    if (typeof item === 'bigint') return { $: 'bigint', value: String(item) };
    if (typeof item === 'number' && (!Number.isFinite(item) || Object.is(item, -0))) return { $: 'number', value: Object.is(item, -0) ? '-0' : String(item) };
    if (typeof item !== 'object' || item === null) return item;
    if (globalThis.Window && item instanceof Window) return 'ref: <Window>';
    if (globalThis.Node && item instanceof Node) return item.nodeType === 9 ? 'ref: <Document>' : 'ref: <Node>';
    if (seen.has(item)) return { $: 'seen', id: seen.get(item) };
    if (item instanceof Date) return { $: 'date', value: item.getTime() };
    if (item instanceof RegExp) return { $: 'regexp', source: item.source, flags: item.flags };
    if (item instanceof URL) return { $: 'url', value: item.href };
    if (item instanceof Error) return { $: 'error', name: item.name, message: item.message, stack: item.stack };
    if (ArrayBuffer.isView(item) && !(item instanceof DataView)) return { $: 'typed', kind: item.constructor.name, items: Array.from(item, visit) };
    const id = seen.size;
    seen.set(item, id);
    if (Array.isArray(item)) return { $: 'array', id, items: Array.from(item, visit) };
    const entries = Object.keys(item).map((key) => [key, visit(item[key])]);
    if (!entries.length && typeof item.toJSON === 'function') return visit(item.toJSON());
    return { $: 'object', id, entries };
  };
  return visit(value);
}

/** The other way round; runs on both sides too. */
function unpack(packed, handles = []) {
  const seen = [];
  const visit = (item) => {
    if (typeof item !== 'object' || item === null) return item;
    switch (item.$) {
      case 'undefined': return undefined;
      case 'bigint': return BigInt(item.value);
      case 'number': return Number(item.value);
      case 'seen': return seen[item.id];
      case 'date': return new Date(item.value);
      case 'regexp': return new RegExp(item.source, item.flags);
      case 'url': return new URL(item.value);
      case 'handle': return handles[item.index];
      case 'error': return Object.assign(new Error(item.message), { name: item.name, stack: item.stack });
      case 'typed': return globalThis[item.kind].from(item.items, visit);
      case 'array': {
        const list = (seen[item.id] = []);
        for (const child of item.items) list.push(visit(child));
        return list;
      }
      default: {
        const object = (seen[item.id] = {});
        for (const [key, child] of item.entries) Object.defineProperty(object, key, { value: visit(child), configurable: true, enumerable: true, writable: true });
        return object;
      }
    }
  };
  return visit(packed);
}

/** The source of an expression that calls what the test passed: a function, a method, an expression, or statements. */
function callable(code) {
  if (typeof code !== 'function') {
    try {
      new Function(`(${code}\n)`);
      return `(() => (${code}\n))`;
    } catch {
      return `(() => (0, eval)(${JSON.stringify(String(code))}))`;
    }
  }
  const source = String(code);
  for (const candidate of [source, `function ${source}`, source.replace(/^async\s+/, 'async function ')]) {
    try {
      new Function(`(${candidate}\n)`);
      return `(${candidate}\n)`;
    } catch {}
  }
  throw new Error('the function passed to the page cannot be read from its source');
}

/** An answer that is kept stays in the page as it is. */
const answer = (value, keep) => (keep ? value : `(${pack})(${value})`);

/** `given` are the arguments of the test's function, in terms of `argument`, the found `elements` and as many `handles`. */
export const inPage = (code, given = 'argument', { handles = 0, keep = false } = {}) => `async (packed, ...elements) => {
  const handles = elements.splice(elements.length - ${handles});
  const argument = (${unpack})(packed, handles);
  return ${answer(`await ${callable(code)}(${given})`, keep)};
}`;

/** Answers with what the test's function returns once that is truthy, or `null` when `left` milliseconds are over. */
export const untilInPage = (code, polling) => `async (packed, left, ...handles) => {
  const argument = (${unpack})(packed, handles);
  const inPage = {
    setTimeout: (...given) => setTimeout(...given),
    requestAnimationFrame: (then) => requestAnimationFrame(then),
    now: () => performance.now(),
  };
  // Goes on whatever the test does to the clock.
  const real = globalThis.__everytestClock?.real ?? inPage;
  const end = real.now() + left;
  const pause = () => new Promise((resolve) => ${typeof polling === 'number' ? `real.setTimeout(resolve, ${polling})` : '{ real.requestAnimationFrame(resolve); real.setTimeout(resolve, 100); }'});
  for (;;) {
    const value = await ${callable(code)}(argument);
    if (value) return value;
    if (real.now() >= end) return null;
    await pause();
  }
}`;

export { pack, unpack };
