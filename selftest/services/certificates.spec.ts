// A service with a certificate that only this computer trusts, as companies give them to their own. The servers here only
// greet: a client that goes on after that took the certificate.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createServer, type Socket } from 'node:net';
import { TLSSocket, createSecureContext } from 'node:tls';
import { everytest, expect, test } from '../project';

/** What a MySQL server says first. Its client then asks for an encrypted connection, in 36 bytes. */
const MYSQL = (() => {
  const flags = 0x0008_8a08; // Encryption, a database, protocol 4.1, and how to sign in.
  const [low, high] = [Buffer.alloc(2), Buffer.alloc(2)];
  low.writeUInt16LE(flags & 0xffff);
  high.writeUInt16LE(flags >>> 16);
  const body = Buffer.concat([
    Buffer.from('\x0a9.0.0\0\x01\0\0\0saltsalt\0', 'latin1'), low, Buffer.from([45, 2, 0]), high, Buffer.from([21]), Buffer.alloc(10),
    Buffer.from('saltsaltsalt\0caching_sha2_password\0', 'latin1'),
  ]);
  return Buffer.concat([Buffer.from([body.length, 0, 0, 0]), body]);
})();

for (const [name, options, use] of [
  ['mongodb', "mongodbOptions: { server: 'mongodb://localhost:PORT/?tls=true' }", 'mongodb.collection("a").count()'],
  ['mysql', "databaseOptions: { server: 'mysql://root:x@localhost:PORT/app?ssl-mode=VERIFY_IDENTITY' }", 'database.query("SELECT 1")'],
  ['rabbitmq', "rabbitmqOptions: { server: 'amqps://guest:guest@localhost:PORT/', management: 'http://localhost:MANAGEMENT' }", 'rabbitmq.declare("a")'],
]) {
  test(`${name} takes a certificate that this computer trusts, and no other`, async ({ project }) => {
    const [key, cert] = ['key.pem', 'cert.pem'].map(file => project.at(file));
    project.write({ '.keep': '' });
    const names = ['-subj', '/CN=localhost', '-addext', 'subjectAltName=DNS:localhost'];
    execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', ...names, '-keyout', key, '-out', cert], { stdio: 'pipe' });
    const secureContext = createSecureContext({ key: readFileSync(key), cert: readFileSync(cert) });
    let taken = 0;
    const encrypt = (way: Socket) => {
      const safe = new TLSSocket(way, { isServer: true, secureContext });
      safe.on('error', () => {}).once('data', () => { taken++; safe.destroy(); });
    };
    const server = createServer(way => {
      way.on('error', () => {});
      if (name !== 'mysql') return encrypt(way);
      way.write(MYSQL);
      way.once('data', () => encrypt(way));
    });
    // All that RabbitMQ is asked before the connection is which virtual hosts there are.
    const management = createServer(way => {
      way.on('error', () => {}).on('data', () => way.write('HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n[]'));
    });
    for (const one of [server, management]) await new Promise<void>(done => one.listen(0, '127.0.0.1', done));
    const port = (one: typeof server) => String((one.address() as { port: number }).port);
    const fixture = use.split('.')[0];
    project.write({
      'everytest.config.ts': `import { defineConfig } from 'everytest';\nexport default defineConfig({ timeout: 15_000, use: { ${options.replace('PORT', port(server)).replace('MANAGEMENT', port(management))} } });\n`,
      'a.spec.ts': `import { test } from 'everytest';\ntest('asks', async ({ ${fixture} }) => { await ${use}; });\n`,
    });
    try {
      const refused = await project.run([everytest, 'check', '--no-session']);
      expect(refused.exitCode).toBe(1);
      expect(taken).toBe(0);
      const trusting = await project.run([everytest, 'check', '--no-session'], { SSL_CERT_FILE: cert });
      expect(taken, trusting.stdout + trusting.stderr).toBeGreaterThan(0);
    } finally {
      for (const one of [server, management]) one.close();
    }
  });
}
