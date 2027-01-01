import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { mongodbOptions: { server: process.env.MONGODB_URL ?? 'mongo:8' } },
});
