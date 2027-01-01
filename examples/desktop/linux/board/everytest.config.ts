import { defineConfig } from 'everytest';

const onWindows = { name: 'board', use: { desktopOptions: { app: 'target/release/board.exe' } } };
const onLinux = ['x11', 'wayland'].map((display) => ({
  name: `board on ${display}`,
  use: { desktopOptions: { app: 'target/release/board', display } },
}));

export default defineConfig({
  timeout: 20_000,
  projects: process.platform === 'win32' ? [onWindows] : onLinux,
});
