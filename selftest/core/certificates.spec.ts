// Certificates are only read when a request needs them, so each first request that does has to find them read.
import { expect, freePort, Project, test } from '../project';

const SERVER = `
import { readFileSync } from 'node:fs';
import http from 'node:http';
import https from 'node:https';
const [plain, safe] = process.argv.slice(2).map(Number);
const own = { key: readFileSync('key.pem'), cert: readFileSync('cert.pem') };
https.createServer(own, (request, response) => response.end('safe')).listen(safe, '127.0.0.1');
http.createServer((request, response) => {
  if (request.url === '/safe') return response.writeHead(302, { location: \`https://127.0.0.1:\${safe}/\` }).end();
  response.end('plain');
}).listen(plain, '127.0.0.1');
`;

/** A project whose server has a certificate that nobody vouches for. */
async function prepare(project: Project, body: string, use = '{}') {
  const [plain, safe] = [await freePort(), await freePort()];
  project.write({
    'server.mjs': SERVER,
    'openssl.cnf': '[req]\nprompt=no\ndistinguished_name=name\nx509_extensions=more\n[name]\nCN=self-test\n[more]\nbasicConstraints=CA:FALSE\nsubjectAltName=IP:127.0.0.1\n',
    'everytest.config.ts': `export default { use: ${use}, webServer: { command: 'node server.mjs ${plain} ${safe}', url: 'http://127.0.0.1:${plain}/' } };`,
    'a.spec.ts': `import { expect, test } from 'everytest';\ntest('asks', async ({ request }) => {\n  const url = 'http://127.0.0.1:${plain}', safe = 'https://127.0.0.1:${safe}';\n  ${body}\n});`,
  });
  const made = await project.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-keyout', 'key.pem', '-out', 'cert.pem', '-config', 'openssl.cnf']);
  expect(made.exitCode, made.said).toBe(0);
}

test('a computer without certificates takes those that Mozilla trusts, and no others', async ({ project }) => {
  test.skip(process.platform !== 'linux', 'elsewhere the system always has certificates');
  await prepare(project, WAYS['a first request']);
  // Found by its open port, as this is about the request alone.
  const config = project.read('everytest.config.ts');
  project.write({ 'everytest.config.ts': config.replace(/url: 'http:\/\/127\.0\.0\.1:(\d+)\/'/, 'port: $1') });
  project.write({ 'none.pem': '' });
  const { exitCode, said } = await project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', '--no-session'], { SSL_CERT_FILE: project.at('none.pem') });
  expect(said).toMatch(/certificate/i);
  expect(said).not.toContain('builder error');
  expect(exitCode).toBe(1);
});

const WAYS = {
  'a first request': "expect(await (await request.get(safe)).text()).toBe('safe');",
  'a request after a plain one': "expect(await (await request.get(url)).text()).toBe('plain');\n  expect(await (await request.get(safe)).text()).toBe('safe');",
  'a redirect from a plain address': "expect(await (await request.get(url + '/safe')).text()).toBe('safe');",
};

for (const [way, body] of Object.entries(WAYS)) {
  test(`${way} is refused when nobody vouches for the certificate`, async ({ project }) => {
    await prepare(project, body);
    const { exitCode, said } = await project.check();
    expect(said).toMatch(/certificate/i);
    expect(exitCode).toBe(1);
  });

  test(`${way} is answered when the test does not mind`, async ({ project }) => {
    await prepare(project, body, '{ ignoreHTTPSErrors: true }');
    const { exitCode, said } = await project.check();
    expect(exitCode, said).toBe(0);
  });

  test(`${way} is answered when the system vouches for the certificate`, async ({ project }) => {
    test.skip(process.platform !== 'linux', 'elsewhere the system keeps certificates where a test should not write');
    await prepare(project, body);
    const { exitCode, said } = await project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', '--no-session'], { SSL_CERT_FILE: project.at('cert.pem') });
    expect(exitCode, said).toBe(0);
  });
}

test('a computer without certificates waits for a plain server, and says why it cannot for a safe one', async ({ project }) => {
  test.skip(process.platform !== 'linux', 'elsewhere the system always has certificates');
  await prepare(project, "expect(await (await request.get(url)).text()).toBe('plain');");
  project.write({ 'none.pem': '' });
  const check = () => project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', '--no-session'], { SSL_CERT_FILE: project.at('none.pem') });
  const plain = await check();
  expect(plain.exitCode, plain.said).toBe(0);
  const config = project.read('everytest.config.ts');
  const [, safe] = config.match(/server\.mjs \d+ (\d+)/)!;
  project.write({ 'everytest.config.ts': config.replace(/url: '[^']*'/, `url: 'https://127.0.0.1:${safe}/'`) });
  const { exitCode, said } = await check();
  expect(said).toContain('No CA certificates were loaded from the system');
  expect(exitCode).toBe(1);
});
