import { MongoDBContainer } from '@testcontainers/mongodb';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new MongoDBContainer('mongo:8').withTmpFs({ '/data/db': 'rw' });
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  provide('address', `${container.getConnectionString()}/?directConnection=true`);
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
