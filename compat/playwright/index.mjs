// What `@playwright/test` means to a test file that EveryTest runs.
globalThis[Symbol.for('everytest.playwright')] = true;

import { strictApi, TimeoutError } from './current.mjs';

export { test, test as default, mergeTests } from './registry.mjs';
export { expect } from './expect.mjs';
export { devices } from './devices.mjs';
export { request } from './request.mjs';

export const errors = { TimeoutError };

// A file that imports one of these still runs, up to where it uses it.
const missing = (name) => strictApi({}, name);
export const chromium = missing('chromium');
export const firefox = missing('firefox');
export const webkit = missing('webkit');
export const selectors = missing('selectors');
export const _electron = missing('_electron');
export const _android = missing('_android');
export const _baseTest = missing('_baseTest');
export const _utilityTest = missing('_utilityTest');

export const defineConfig = (...configs) =>
  configs.reduce((merged, config) => ({ ...merged, ...config, use: { ...merged.use, ...config.use }, expect: { ...merged.expect, ...config.expect } }), {});

export const mergeExpects = (...expects) => expects.at(-1);
