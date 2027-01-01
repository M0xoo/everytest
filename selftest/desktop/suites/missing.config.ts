import { defineConfig } from 'everytest';

export default defineConfig({ testDir: '.', use: { desktopOptions: { app: './Nowhere.app' } } });
