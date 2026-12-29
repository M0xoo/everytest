import { defineConfig } from 'everytest';

const app = process.platform === 'win32' ? '../../examples/desktop/windows/build/Notes.exe' : '../../examples/desktop/app/build/Notes.app';
const shown = process.env.SHOWN ? { shown: true } : {};

export default defineConfig({
  timeout: 20_000,
  fullyParallel: true,
  use: { desktopOptions: { app, env: { EFFECTS: process.env.EFFECTS ?? '' }, ...shown } },
});
