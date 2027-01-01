import { defineConfig } from 'everytest';

export default defineConfig({ outputDir: '.everytest/results', timeout: 90_000, fullyParallel: true });
