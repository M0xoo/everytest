import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { redisOptions: { server: process.env.REDIS_URL ?? 'redis:8' } },
});
