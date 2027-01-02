import { defineConfig } from 'everytest';

export default defineConfig({
  use: { kafkaOptions: { server: 'apache/kafka-native:4.4.0' } },
});
