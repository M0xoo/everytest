import { defineConfig } from 'everytest';

export default defineConfig({
  testIgnore: 'windows/**',
  timeout: 20_000,
  fullyParallel: true,
  use: { desktopOptions: { app: 'app/build/Notes.app', env: { NOTES_AWAY: '1' } } },
});
