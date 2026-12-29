import { defineConfig } from 'everytest';

export default defineConfig({ timeout: 120_000, fullyParallel: true, use: { desktopOptions: { app: '../examples/desktop/windows/build/Order.exe' } } });
