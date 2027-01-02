import { defineConfig } from 'everytest';

export default defineConfig({
  use: { rabbitmqOptions: { server: 'rabbitmq:4' } },
});
