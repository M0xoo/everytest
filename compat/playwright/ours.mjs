// What `everytest` means to a test file: all of Playwright, with an `expect` that does not pause as Playwright's.
export * from './index.mjs';
export { default } from './index.mjs';
export { ours as expect } from './expect.mjs';
