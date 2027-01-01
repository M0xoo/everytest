import { defineConfig } from 'everytest';

export default defineConfig({
  use: { databaseOptions: { server: process.env.DATABASE_URL ?? 'postgres:18', setup: ['schema.sql'] } },
});
