import { GenericContainer, Wait } from 'testcontainers';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new GenericContainer('versity/versitygw:v1.12.0')
    .withExposedPorts(7070)
    .withTmpFs({ '/files': 'rw', '/about': 'rw' })
    .withEnvironment({ ROOT_ACCESS_KEY: 'tester', ROOT_SECRET_KEY: process.env.S3_KEY! })
    .withCommand(['--port', ':7070', 'posix', '--sidecar', '/about', '/files'])
    .withWaitStrategy(Wait.forListeningPorts());
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  provide('address', `http://${container.getHost()}:${container.getMappedPort(7070)}`);
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
