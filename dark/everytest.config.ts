import { defineConfig } from 'everytest';
export default defineConfig({ timeout: 600_000, workers: 1, use: { iosOptions: { udid: process.env.PHONE, app: process.env.APP } } });
