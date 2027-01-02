import { RedisContainer } from '@testcontainers/redis';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new RedisContainer('redis:8-alpine').withTmpFs({ '/data': 'rw' });
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  provide('address', container.getConnectionUrl());
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
