import { defineConfig } from 'everytest';

export default defineConfig({
  testIgnore: 'windows/**',
  timeout: 30_000,
  expect: { timeout: 2_000 },
  use: { actionTimeout: 2_000, desktopOptions: { app: '../../examples/desktop/app/build/Notes.app', env: { EFFECTS: process.env.EFFECTS ?? '' } } },
});
