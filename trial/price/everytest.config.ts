import { defineConfig } from 'everytest';
export default defineConfig({ workers: 2, retries: 0, use: { baseURL: process.env.APP } });
