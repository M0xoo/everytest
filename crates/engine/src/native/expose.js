(name) => {
  if (!globalThis.__everytest) Object.defineProperty(globalThis, '__everytest', { value: { last: 0, waiting: new Map() } });
  const calls = globalThis.__everytest;
  const send = globalThis.__everytest_call;
  globalThis[name] = (...given) =>
    new Promise((resolve, reject) => {
      const id = ++calls.last;
      calls.waiting.set(id, { resolve, reject });
      send(JSON.stringify({ name, id, given: pack(given) }));
    });
}
