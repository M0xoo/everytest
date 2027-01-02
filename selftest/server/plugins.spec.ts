// Whoever runs a server can put a program of their own in the place of ours, and is told what is wrong with it.
import { createHmac } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, request as ask } from 'node:http';
import { join } from 'node:path';
import type { AddressInfo } from 'node:net';
import { freePort } from '../project';
import { place } from './aws';
import { ended, expect, removeMachines, started, test as base } from './team';

const everytest = process.env.EVERYTEST_UNDER_TEST!;
const KEY = 'the-key-of-the-page';
const PAGE = ['page=https://acme.com/sign-in', `key=${KEY}`];

/** Runs everytest in a folder of this test. */
const test = base.extend<{ run: (...given: string[]) => Promise<{ said: string; exitCode: number }>; folder: string }>({
  folder: async ({}, use, info) => {
    mkdirSync(info.outputPath(), { recursive: true });
    await use(info.outputPath());
  },
  run: async ({ terminal, folder }, use) => {
    await use(async (...given) => {
      const { stdout, stderr, exitCode } = await terminal.exec([everytest, ...given], { cwd: folder, env: { SIGN_IN_KEY: KEY } });
      return { said: stdout + stderr, exitCode };
    });
  },
});

test('new plugins pass their checks', async ({ run }) => {
  test.setTimeout(120_000);
  for (const [kind, ...options] of [['storage', 'file=check.json'], ['files', 'folder=check'], ['sign-in', ...PAGE], ['ci', `key=${KEY}`], ['machines', 'folder=machines']]) {
    expect((await run('plugin', 'new', kind, `${kind}.mjs`)).exitCode).toBe(0);
    const { said, exitCode } = await run('plugin', 'check', `./${kind}.mjs`, ...options);
    expect(said).toContain('✓ says which options it has');
    expect(said).not.toContain('✗');
    expect(exitCode).toBe(0);
  }
});

test('ours pass the same checks', async ({ run }) => {
  const github = ['service=github', 'client-id=everytest', 'client-secret=anything'];
  for (const [name, ...options] of [['storage', 'file=check.db'], ['oauth', ...github], ['oidc', 'service=github']]) {
    const { said, exitCode } = await run('plugin', 'check', name, ...options);
    expect(said).not.toContain('✗');
    expect(exitCode).toBe(0);
  }
});

test('so does aws, with a table and a bucket', async ({ shape, terminal, folder }) => {
  test.skip(shape !== 'aws', 'needs servers that talk like DynamoDB and S3');
  const { name, env } = await place();
  // AWS has one name for all its services, and here each has an address of its own.
  const both = createServer((asked, answer) => {
    const { hostname, port } = new URL(asked.headers['x-amz-target'] ? process.env.SELFTEST_DYNAMODB! : process.env.SELFTEST_S3!);
    const passed = ask({ hostname, port, method: asked.method, path: asked.url, headers: asked.headers }, got => {
      answer.writeHead(got.statusCode!, got.headers);
      got.pipe(answer);
    });
    asked.pipe(passed);
  });
  await new Promise<void>(resolve => both.listen(0, '127.0.0.1', resolve));
  const endpoint = `endpoint=http://127.0.0.1:${(both.address() as AddressInfo).port}`;
  const { stdout, stderr, exitCode } = await terminal.exec([everytest, 'plugin', 'check', 'aws', `table=${name}`, `bucket=${name}`, endpoint], { cwd: folder, env });
  both.closeAllConnections();
  both.close();
  expect(stdout + stderr).toContain('✓ says which options it has');
  expect(stdout + stderr).not.toContain('✗');
  expect(exitCode).toBe(0);
});

const FAULTS: [kind: string, what: string, from: string, to: string, says: string][] = [
  ['ci', 'believes what nobody signed', 'given.length !== expected.length || !timingSafeEqual(given, expected)', 'false', '✗ refuses a token that nobody signed'],
  ['storage', 'does a part of the changes', 'some(({ key, version }) => versionOf(key) !== (version ?? null))) return false;', 'every(() => false)) return false;', '✗ does all changes or none'],
  ['storage', 'uses a version again', '++all.last', '(versionOf(key) ?? 0) + 1', '✗ never gives a key a version it had before'],
  ['storage', 'sorts by UTF-16', '.sort(byBytes)', '.sort()', '✗ lists a group in the order of the bytes'],
  ['storage', 'keeps what expired', '!(entry.expires <= Date.now() / 1000)', 'true', '✗ forgets what expired'],
  ['storage', 'forgets it all when it ends', "resolve(directory, options.file ?? 'everytest.json')", "resolve(directory, `${process.pid}.json`)", '✗ still knows it after it was started again'],
  ['files', 'drops nothing', 'name.startsWith(prefix)', 'false', '✗ keeps files'],
  ['files', 'forgets them when it ends', "options.folder ?? 'files'", 'String(process.pid)', '✗ still knows it'],
  ['sign-in', 'believes whoever comes back', "if (!id || !name || !proof) throw failure('invalid', 'the page did not say who you are');", "if (!proof) return { id: '7', name: 'ada' };", 'it signed in "ada", with no proof of who that is'],
  ['sign-in', 'has no page', 'url: url.href', "url: ''", '✗ says where the browser has to go'],
  ['machines', 'starts one for a wish that nobody can meet', 'if (wish) throw', 'if (false) throw', '✗ refuses a wish that it cannot meet'],
  ['machines', 'tells a server of the machines of others', '(place, { owner }) => (existsSync(join(place, owner)) ? readdirSync(join(place, owner)) : []).filter(name => isOn(place, owner, name))', 'place => readdirSync(place).flatMap(owner => readdirSync(join(place, owner)).filter(name => isOn(place, owner, name)))', '✗ keeps the machines of two servers apart'],
  ['machines', 'forgets that one ends by itself', '> Date.now()', '> 0', '✗ ends a machine whose time is over, though nobody asks'],
  ['machines', 'complains of one that is gone', 'return {};', 'throw failure(\'invalid\', \'there is none\');', '✗ stops a machine, and says nothing of one that is gone'],
  ['machines', 'runs a program for a machine that is gone', 'throw failure(\'closed\', `${machine} is not on`)', 'void 0', '✗ has no way to a machine that is gone'],
  ['machines', 'has no way to its machines', 'kinds: [\'machines\', \'connection\']', 'kinds: [\'machines\']', '✗ has a way to its machines'],
  ['machines', 'sends the key of a machine where all can read it', 'if (place && action === \'offer\') return offer();', 'if (place && action === \'offer\') return offer(); if (place && action === \'reach\') return { url: \'http://machines.acme.com\' };', '✗ has a way to its machines: the `url`'],
  ['machines', 'says how to get to a machine that is gone', 'if (place && action === \'offer\') return offer();', 'if (place && action === \'offer\') return offer(); if (place && action === \'reach\') return { url: \'https://machines.acme.com\' };', '✗ has no way to a machine that is gone'],
];

for (const [kind, what, from, to, says] of FAULTS) {
  test(`plugin check finds a ${kind} that ${what}`, async ({ run, folder }) => {
    test.setTimeout(120_000);
    await run('plugin', 'new', kind, 'ours.mjs');
    const code = readFileSync(join(folder, 'ours.mjs'), 'utf8');
    expect(code).toContain(from);
    writeFileSync(join(folder, 'ours.mjs'), code.replace(from, () => to));
    const { said, exitCode } = await run('plugin', 'check', './ours.mjs', ...{ storage: ['file=check.json'], files: ['folder=check'], 'sign-in': PAGE, ci: [`key=${KEY}`], machines: ['folder=machines'] }[kind]!);
    expect(said).toContain(says);
    expect(exitCode).toBe(1);
  });
}

// Its machines are gotten to at an address, and not through the server.
const reach = `
function reach(place, { owner, name }) {
  if (!isOn(place, owner, name)) throw failure('closed', \`\${name} is not on\`);
  const { url, token } = JSON.parse(readFileSync(join(place, '../door.json'), 'utf8'));
  return { url: \`\${url}/\${name}\`, headers: { 'x-aws-proxy-auth': token } };
}
`;

for (const [what, pass, says, code] of [['gets to a machine at the address of its plugin', 'token', '✓ carries on a run after it was killed three times', 0], ['finds an address that lets nobody in', "'another'", '✗ starts EveryTest on the machine', 1]] as const) {
  test(`plugin check ${what}`, async ({ run, folder }) => {
    test.setTimeout(120_000);
    const machines = mkdtempSync('/tmp/em-');
    const door = await started(['node', join(__dirname, 'door.mjs'), machines], machines, {});
    await run('plugin', 'new', 'machines', 'ours.mjs');
    let source = readFileSync(join(folder, 'ours.mjs'), 'utf8');
    for (const [from, to] of [
      ["kinds: ['machines', 'connection']", "kinds: ['machines']"],
      ["    if (place && action === 'offer')", "    if (place && action === 'reach') return reach(place, params);\n    if (place && action === 'offer')"],
      ['const places =', `${reach.replace("'x-aws-proxy-auth': token", `'x-aws-proxy-auth': ${pass}`)}\nconst places =`],
    ] as const) {
      expect(source).toContain(from);
      source = source.replace(from, () => to);
    }
    writeFileSync(join(folder, 'ours.mjs'), source);
    const { said, exitCode } = await run('plugin', 'check', './ours.mjs', `folder=${machines}/on`);
    await ended(door.process);
    removeMachines(machines);
    rmSync(machines, { recursive: true, force: true });
    expect(said).toContain('✓ has a way to its machines (without the server)');
    expect(said).toContain('On the machine, at the address of `reach`:');
    expect(said).toContain(says);
    expect(exitCode).toBe(code);
  });
}

test('a way to the machine of a server is checked without one', async ({ run }) => {
  test.setTimeout(120_000);
  const ours = await run('plugin', 'check', 'cloud');
  expect(ours.said).toContain('✓ gives up when the server refuses the run');
  expect(ours.said).toContain('✓ carries on a run after it was killed three times');
  expect(ours.said).not.toContain('✗');
  expect(ours.exitCode).toBe(0);
  // It asks the server only after it has answered `start`.
  const another = await run('plugin', 'check', join(__dirname, '../strangers/programs/way.py'));
  expect(another.said.match(/✗[^:\n]*/g)).toEqual(['✗ gives up when the server refuses the run']);
  expect(another.exitCode).toBe(1);
});

test('a plugin of several kinds is checked as each that its options are for', async ({ run, folder }) => {
  await run('plugin', 'new', 'storage', 'ours.mjs');
  const code = readFileSync(join(folder, 'ours.mjs'), 'utf8');
  const withKinds = (kinds: string) => {
    expect(code).toContain("kinds: ['storage', 'files']");
    writeFileSync(join(folder, 'ours.mjs'), code.replace("kinds: ['storage', 'files']", `kinds: [${kinds}]`));
    return run('plugin', 'check', './ours.mjs', 'file=check.json');
  };
  const one = await withKinds("'storage', 'files', 'machines'");
  expect(one.said).toContain('✓ keeps a value as it is');
  expect(one.said).not.toMatch(/✗|As `/);
  expect(one.exitCode).toBe(0);
  const both = await withKinds("'storage', 'files', 'sign-in'");
  expect(both.said).toMatch(/As `storage`:[^]*✓ keeps a value as it is[^]*As `sign-in`:[^]*✗/);
  expect(both.exitCode).toBe(1);
});

test('a server works the same with both in the place of ours', async ({ run, folder, person, request }) => {
  await run('plugin', 'new', 'storage', 'storage.mjs');
  await run('plugin', 'new', 'sign-in', 'sign-in.mjs');
  // The page of the company, which knows who sits at the browser.
  const page = createServer((asked, response) => {
    const given = new URL(asked.url!, 'http://localhost').searchParams;
    const [state, name] = [given.get('state')!, asked.headers['x-person'] as string];
    const back = new URL(given.get('back')!);
    const proof = createHmac('sha256', KEY).update([state, `id-${name}`, name].join('\n')).digest('hex');
    for (const [key, value] of Object.entries({ state, id: `id-${name}`, name, proof })) back.searchParams.set(key, value);
    response.writeHead(302, { location: back.href }).end();
  });
  await new Promise<void>(resolve => page.listen(0, '127.0.0.1', resolve));
  const address = `http://127.0.0.1:${(page.address() as AddressInfo).port}/`;
  const config = (more = '') => `listen: 127.0.0.1:${port}
storage: { plugin: ./storage.mjs, file: everytest.json${more} }
sign-in:
  acme: { plugin: ./sign-in.mjs, title: Acme, page: "${address}", key: { secret: SIGN_IN_KEY } }
`;
  const port = await freePort();
  writeFileSync(join(folder, 'server.yml'), config());
  const start = () => started([everytest, 'server'], folder, { SIGN_IN_KEY: KEY });
  let server = await start();
  try {
    const ada = person('ada');
    const signedIn = await ada.run(['login'], { EVERYTEST_SERVER: server.address });
    expect(signedIn.stdout, signedIn.stderr).toContain(`signed in to ${server.address} as ada`);
    await ended(server.process);
    server = await start();
    const { token } = JSON.parse(readFileSync(join(ada.home, '.config/everytest/servers.json'), 'utf8'))[server.address];
    const me = await request.get(`${server.address}/v1/me`, { headers: { authorization: `Bearer ${token}` } });
    expect(await me.json()).toMatchObject({ name: 'ada' });
  } finally {
    await ended(server.process);
    page.close();
  }
  writeFileSync(join(folder, 'server.yml'), config(', fil: x'));
  const refused = await run('server');
  expect(refused.said).toContain('there is no option "fil". Did you mean "file"?');
  expect(refused.exitCode).not.toBe(0);
});
