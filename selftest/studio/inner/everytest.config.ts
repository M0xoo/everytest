import { defineConfig } from 'everytest';

export default defineConfig({ use: { actionTimeout: 1000 }, expect: { timeout: 1000 } });
