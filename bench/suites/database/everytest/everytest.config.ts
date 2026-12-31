import { defineConfig } from 'everytest';

export default defineConfig({ timeout: 15_000, fullyParallel: true, use: { databaseOptions: { setup: ['schema.sql'] } } });
