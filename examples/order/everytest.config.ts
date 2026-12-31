import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: {
    databaseOptions: { server: 'postgres:18', setup: ['schema.sql'] },
    kafkaOptions: { server: 'apache/kafka-native:4.4.0' },
  },
});
