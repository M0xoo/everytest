import { defineConfig } from 'everytest';

export default defineConfig({
  use: { redisOptions: { server: 'redis:8-alpine' } },
});
