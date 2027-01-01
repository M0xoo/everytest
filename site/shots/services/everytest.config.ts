import { defineConfig } from 'everytest';

// The servers that the guides name.
export default defineConfig({
  timeout: 120_000,
  use: {
    databaseOptions: { setup: ['schema.sql'] },
    redisOptions: { server: 'redis:8' },
    mongodbOptions: { server: 'mongo:8' },
    rabbitmqOptions: { server: 'rabbitmq:4' },
    kafkaOptions: { server: 'apache/kafka-native:4.4.0' },
    s3Options: { server: 'versity/versitygw:v1.12.0' },
  },
});
