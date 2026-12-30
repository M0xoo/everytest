import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { kafkaOptions: { server: process.env.KAFKA_IMAGE ?? 'apache/kafka-native:4.4.0' } },
});
