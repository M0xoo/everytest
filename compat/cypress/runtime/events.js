// Listeners of `Cypress`, which stay for the whole file, and of `cy`, which go with their test.

const listeners = { file: new Map(), test: new Map() };

const listening = (kind, self) => ({
  on(name, callback) {
    if (typeof callback !== 'function') throw new TypeError('The listener must be a function');
    const all = listeners[kind];
    all.set(name, [...(all.get(name) ?? []), { callback }]);
    return self();
  },
  once(name, callback) {
    const all = listeners[kind];
    all.set(name, [...(all.get(name) ?? []), { callback, isOnce: true }]);
    return self();
  },
  off(name, callback) {
    const all = listeners[kind];
    all.set(name, (all.get(name) ?? []).filter((one) => one.callback !== callback));
    return self();
  },
  removeListener(name, callback) {
    return this.off(name, callback);
  },
  removeAllListeners(name) {
    if (name) listeners[kind].delete(name);
    else listeners[kind].clear();
    return self();
  },
  listeners: (name) => (listeners[kind].get(name) ?? []).map(({ callback }) => callback),
  emit: (name, ...given) => tell(name, ...given).length > 0,
});

/** Calls everyone who listens, those of the test first, and answers what they said. */
const tell = (name, ...given) => {
  const said = [];
  for (const kind of ['test', 'file']) {
    for (const one of [...(listeners[kind].get(name) ?? [])]) {
      if (one.isOnce) listeners[kind].set(name, listeners[kind].get(name).filter((other) => other !== one));
      said.push(one.callback.apply(state.context, given));
    }
  }
  return said;
};

const isHeard = (name) => ['test', 'file'].some((kind) => listeners[kind].get(name)?.length);
