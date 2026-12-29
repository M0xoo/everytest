import { defineConfig } from 'everytest';

const app = {
  darwin: '../../examples/desktop/app/build/Notes.app',
  win32: '../../examples/desktop/windows/build/Notes.exe',
  linux: './recorder.py',
}[process.platform as string];
const shown = process.env.SHOWN ? { shown: true } : {};
const display = process.env.ON ? { display: process.env.ON } : {};

export default defineConfig({
  timeout: 20_000,
  fullyParallel: true,
  use: { desktopOptions: { app, env: { EFFECTS: process.env.EFFECTS ?? '' }, ...shown, ...display } },
});
