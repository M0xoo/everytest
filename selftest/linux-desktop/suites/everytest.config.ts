import { defineConfig } from 'everytest';

const app = '../../../examples/desktop/linux/notes.py';

export default defineConfig({
  testDir: '.',
  timeout: 20_000,
  use: { actionTimeout: 1_000, screenshot: 'only-on-failure' },
  projects: [
    { name: 'x11', use: { desktopOptions: { app, display: 'x11' } } },
    { name: 'wayland', use: { desktopOptions: { app, display: 'wayland' } } },
    { name: 'silent', use: { desktopOptions: { app, env: { GTK_A11Y: 'none' } } } },
    { name: 'missing', use: { desktopOptions: { app: './nowhere' } } },
  ],
});
