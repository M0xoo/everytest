import { defineConfig } from 'everytest';

// Two machines at once is what a new AWS account may have.
export default defineConfig({ fullyParallel: true, workers: 2 });
