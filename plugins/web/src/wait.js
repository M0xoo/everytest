// Answers once something changed after `since`, or after `limit` milliseconds.
(since, limit) =>
  new Promise((resolve) => {
    const changes = globalThis.everytestChanges;
    if (!changes || changes.count !== since) return resolve();
    const done = () => {
      clearTimeout(timer);
      changes.listeners.delete(done);
      resolve();
    };
    const timer = setTimeout(done, limit);
    changes.listeners.add(done);
  })
