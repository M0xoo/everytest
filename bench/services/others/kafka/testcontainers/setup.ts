import { GenericContainer, Wait } from 'testcontainers';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new GenericContainer('apache/kafka-native:4.4.0')
    .withExposedPorts({ container: 9092, host: 19092 })
    .withEnvironment({
      KAFKA_NODE_ID: '1',
      KAFKA_PROCESS_ROLES: 'broker,controller',
      KAFKA_LISTENERS: 'PLAINTEXT://:9092,CONTROLLER://:9093',
      KAFKA_ADVERTISED_LISTENERS: 'PLAINTEXT://127.0.0.1:19092',
      KAFKA_CONTROLLER_LISTENER_NAMES: 'CONTROLLER',
      KAFKA_LISTENER_SECURITY_PROTOCOL_MAP: 'CONTROLLER:PLAINTEXT,PLAINTEXT:PLAINTEXT',
      KAFKA_CONTROLLER_QUORUM_VOTERS: '1@localhost:9093',
      KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR: '1',
      KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS: '0',
    })
    .withWaitStrategy(Wait.forLogMessage('Kafka Server started'));
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  provide('address', '127.0.0.1:19092');
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
