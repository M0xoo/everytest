// What `@playwright/test` means to a test file that EveryTest runs.
globalThis[Symbol.for('everytest.playwright')] = true;

export { test, test as default, mergeTests } from './registry.mjs';
export { expect } from './expect.mjs';
export { devices } from './devices.mjs';
export { request } from './request.mjs';

export const defineConfig = (...configs) =>
  configs.reduce((merged, config) => ({ ...merged, ...config, use: { ...merged.use, ...config.use }, expect: { ...merged.expect, ...config.expect } }), {});

export const mergeExpects = (...expects) => expects.at(-1);
