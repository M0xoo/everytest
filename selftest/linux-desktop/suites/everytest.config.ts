import { defineConfig } from 'everytest';

const app = '../../../examples/desktop/linux/notes.py';
const env = { RECORDS: process.env.RECORDS ?? '', ...(process.env.IGNORES && { IGNORES: '1' }) };
const recorder = { app: '../recorder.py', env };

export default defineConfig({
  testDir: '.',
  timeout: 20_000,
  expect: { timeout: process.env.IGNORES ? 1_000 : 5_000 },
  use: { actionTimeout: 1_000, screenshot: 'only-on-failure' },
  projects: [
    { name: 'x11', use: { desktopOptions: { app, display: 'x11' } } },
    { name: 'wayland', use: { desktopOptions: { app, display: 'wayland' } } },
    { name: 'effects on x11', use: { actionTimeout: 10_000, desktopOptions: { ...recorder, display: 'x11' } } },
    { name: 'effects on wayland', use: { actionTimeout: 10_000, desktopOptions: { ...recorder, display: 'wayland' } } },
    ...['gtk3', 'gtk4', 'qt'].flatMap((toolkit) =>
      ['x11', 'wayland'].map((display) => ({
        name: `secrets in ${toolkit} on ${display}`,
        use: { actionTimeout: 10_000, desktopOptions: { app: '../secrets.py', args: [toolkit], display } },
      })),
    ),
    { name: 'silent', use: { desktopOptions: { app, env: { GTK_A11Y: 'none' } } } },
    { name: 'missing', use: { desktopOptions: { app: './nowhere' } } },
  ],
});
