import { defineConfig } from 'everytest';

export default defineConfig({ workers: 1, reporter: [['list'], ['json', { outputFile: 'report.json' }]] });
