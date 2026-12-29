import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 30_000,
  expect: { timeout: 2_000 },
  use: { actionTimeout: 2_000, desktopOptions: { app: '../../../examples/desktop/windows/build/Notes.exe' } },
});
