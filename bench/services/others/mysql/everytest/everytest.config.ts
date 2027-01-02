import { defineConfig } from 'everytest';

export default defineConfig({
  use: { databaseOptions: { server: 'mysql:9', setup: ['../schema.sql'] } },
});
