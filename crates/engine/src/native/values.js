// Carries values between a test and the page as JSON, without losing what JSON cannot say.
// `values.rs` does the same on the other side.

function pack(value) {
  const seen = new Map();
  const visit = (item) => {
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

function unpack(packed, handles = []) {
  const seen = [];
  const visit = (item) => {
    if (typeof item !== 'object' || item === null) return item;
    switch (item.$) {
      case 'undefined': return undefined;
      case 'bigint': return BigInt(item.value);
      case 'number': return Number(item.value);
      case 'seen': return seen[item.id];
      case 'date': return new Date(item.value ?? NaN);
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
