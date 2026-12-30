import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { databaseOptions: { server: process.env.DATABASE_URL ?? 'mysql:9', setup: ['schema.sql'] } },
});
