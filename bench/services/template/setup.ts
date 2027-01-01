import { readFileSync } from 'node:fs';
import { PostgreSqlContainer } from '@testcontainers/postgresql';
import { Client } from 'pg';
import type { TestProject } from 'vitest/node';

export default async function ({ provide }: TestProject) {
  let wanted = new PostgreSqlContainer('postgres:18-alpine').withTmpFs({ '/var/lib/postgresql': 'rw' });
  if (process.env.REUSE) wanted = wanted.withReuse();
  const container = await wanted.start();
  const address = container.getConnectionUri();
  const admin = new Client({ connectionString: address });
  await admin.connect();
  if (!(await admin.query("SELECT FROM pg_database WHERE datname = 'made'")).rowCount) {
    await admin.query('CREATE DATABASE made');
    const made = new Client({ connectionString: address.replace(/[^/]+$/, 'made') });
    await made.connect();
    await made.query(readFileSync('../schema.sql', 'utf8'));
    await made.end();
  }
  await admin.end();
  provide('address', address);
  return async () => {
    if (!process.env.REUSE) await container.stop();
  };
}

declare module 'vitest' {
  export interface ProvidedContext {
    address: string;
  }
}
