import { defineConfig, devices } from 'everytest';
export default defineConfig({ workers: 2, timeout: 10_000, projects: [{ name: 'webkit', use: { ...devices['Desktop Safari'], deviceScaleFactor: 1 } }] });
