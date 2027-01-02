import { defineConfig } from 'everytest';

const onWindows = { name: 'board', use: { desktopOptions: { app: 'target/release/board.exe' } } };
const onMac = [false, true].map((shown) => ({
  name: shown ? 'board, shown' : 'board',
  use: { desktopOptions: { app: 'target/Board.app', shown } },
}));
const onLinux = ['x11', 'wayland'].map((display) => ({
  name: `board on ${display}`,
  use: { desktopOptions: { app: 'target/release/board', display } },
}));

export default defineConfig({
  timeout: 20_000,
  projects: { win32: [onWindows], darwin: onMac }[process.platform as string] ?? onLinux,
});
