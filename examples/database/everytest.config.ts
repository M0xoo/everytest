import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 10_000,
  use: { databaseOptions: { setup: ['schema.sql'] } },
});
