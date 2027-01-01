import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { rabbitmqOptions: { server: process.env.RABBITMQ_URL ?? 'rabbitmq:4' } },
});
