import { defineConfig } from 'everytest';

export default defineConfig({
  testDir: '.',
  timeout: 20_000,
  use: { actionTimeout: 1_000, desktopOptions: { app: '../../../examples/desktop/app/build/Notes.app', env: { NOTES_AWAY: '1' } } },
});
