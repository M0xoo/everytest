import { defineConfig } from 'everytest';

export default defineConfig({
  use: { databaseOptions: { server: 'postgres:18-alpine', setup: ['../schema.sql'] } },
});
