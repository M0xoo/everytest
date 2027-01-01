import { RabbitMQContainer } from '@testcontainers/rabbitmq';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new RabbitMQContainer('rabbitmq:4').withTmpFs({ '/var/lib/rabbitmq': 'rw' });
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  provide('address', container.getAmqpUrl());
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
