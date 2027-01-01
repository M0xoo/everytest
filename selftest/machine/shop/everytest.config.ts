import { defineConfig } from 'everytest';

export default defineConfig({ outputDir: 'out', use: { trace: 'on' }, reporter: [['list'], ['json', { outputFile: 'report.json' }]] });
