import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 20_000,
  projects: ['x11', 'wayland'].map((display) => ({
    name: `board on ${display}`,
    use: { desktopOptions: { app: 'target/release/board', display } },
  })),
});
