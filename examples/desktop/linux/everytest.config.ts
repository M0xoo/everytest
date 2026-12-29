import { defineConfig } from 'everytest';

const apps = ['notes', 'workbench', 'order'];
const displays = ['x11', 'wayland'];

export default defineConfig({
  timeout: 20_000,
  fullyParallel: true,
  projects: displays.flatMap((display) =>
    apps.map((app) => ({
      name: `${app} on ${display}`,
      testMatch: `${app}.spec.ts`,
      use: { desktopOptions: { app: `${app}.py`, display } },
    })),
  ),
});
