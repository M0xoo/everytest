// Whom a run calls, as the kernel of Linux sees it: EveryTest, its plugins, its session and the browser.
import { spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { everytest, expect, test, type Project } from '../project';

test.skip(process.platform !== 'linux', 'strace is for Linux');

/** Runs the tests, ends the session, and says which addresses any of the programs called, each once. */
async function called(project: Project) {
  if (spawnSync('strace', ['-V']).error) throw new Error('this needs strace: apt-get install strace');
  const trace = ['strace', '-f', '-qq', '-yy', '-s', '0', '--seccomp-bpf', '-e', 'trace=connect,sendto,sendmsg,sendmmsg', '-o', project.at('calls')];
  const { said, exitCode } = await project.run([...trace, 'sh', '-c', `'${everytest}' check; code=$?; '${everytest}' stop; exit $code`]);
  // Connecting a UDP socket sends nothing yet: so Chrome asks the kernel whether there is a way for IPv6.
  const calls = project.read('calls').split('\n').filter((line) => !/ connect\(\d+<UDP/.test(line));
  const addresses = calls.flatMap((line) => {
    const named = /sin6?_port=htons\((\d+)\).*?"([^"]+)"/.exec(line);
    const connected = /<UDP[^>]*->(.+?)\]>/.exec(line);
    return named ? [`${named[2]}:${named[1]}`] : connected ? [connected[1]] : [];
  });
  return { said, exitCode, addresses: [...new Set(addresses)].sort() };
}

test('a run calls only whom its tests call', async ({ project }) => {
  const server = createServer((_, response) => response.setHeader('content-type', 'text/html').end('<h1>Here</h1>'));
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const here = `127.0.0.1:${(server.address() as { port: number }).port}`;
  const all = `import { test, expect } from 'everytest';
test('a page', async ({ page }) => {
  await page.goto('http://${here}');
  await expect(page.getByRole('heading')).toHaveText('Here');
});
test('a request', async ({ request }) => { expect((await request.get('http://${here}')).status()).toBe(200); });
test('a program', async ({ terminal }) => { await terminal.run('echo hello'); await expect(terminal).toHaveExitCode(0); });
`;
  try {
    project.write({ 'all.spec.ts': all });
    const first = await called(project);
    expect(first.exitCode, first.said).toBe(0);
    expect(first.addresses).toEqual([here]);
    // Calls to others are seen: to one where nobody answers, and to whoever knows the address of a name.
    const others = ['192.0.2.1:81', 'nobody.invalid'].map((host) => `await request.get('http://${host}', { timeout: 300 }).catch(() => {});`);
    project.write({ 'all.spec.ts': `${all}test('others', async ({ request }) => { ${others.join(' ')} });\n` });
    const second = await called(project);
    expect(second.addresses).toEqual(expect.arrayContaining([here, '192.0.2.1:81', expect.stringMatching(/:53$/)]));
  } finally {
    server.close();
  }
});
