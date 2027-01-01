import { defineConfig } from 'everytest';

// build.ps1 builds the app first.
export default defineConfig({
  timeout: 20_000,
  use: { desktopOptions: { app: 'build/Notes.exe' } },
});
