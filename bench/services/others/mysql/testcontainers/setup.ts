import { MySqlContainer } from '@testcontainers/mysql';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new MySqlContainer('mysql:9').withRootPassword('test').withTmpFs({ '/var/lib/mysql': 'rw' });
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  provide('address', container.getConnectionUri(true));
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
