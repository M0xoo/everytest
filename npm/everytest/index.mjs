// EveryTest brings what a test imports itself; this package has the program and the types.
const outside = () => {
  throw new Error('Tests that import from "everytest" are run with `everytest check`.');
};

export { outside as test, outside as default, outside as expect, outside as defineConfig, outside as mergeTests };
export { outside as mergeExpects };
export const devices = {};
export const request = new Proxy({}, { get: outside });
