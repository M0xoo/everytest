// Connections of one's own: a command, or a plugin, and whether they may run.
import { counting, expect, pairs, test } from './office';

const AFAR = ['check', '--on', 'office'];

async function ask({ terminal, office }: { terminal: any; office: any }, answer: string) {
  await terminal.run(['env', '-u', 'CI', ...pairs(office.env), office.everytest, ...AFAR], { cwd: office.project, rows: 60, columns: 200 });
  await expect(terminal.getByText('[y/N]')).toBeVisible();
  await terminal.submit(answer);
}

test('a command is asked about once, and then runs', async ({ terminal, office }) => {
  office.write({ 'machines.yml': 'office:\n  machines: { linux: box }\n  connection: { command: "ssh -T -o BatchMode=yes {name}" }\n' });
  const unasked = await office.run(AFAR);
  expect(unasked.exitCode).toBe(1);
  expect(unasked.stderr).toContain('ssh -T -o BatchMode=yes box');
  expect(unasked.stderr).toContain('Run the same command in a terminal to be asked');
  await ask({ terminal, office }, 'n');
  await expect(terminal).toHaveExitCode(1);
  await ask({ terminal, office }, 'y');
  await expect(terminal).toHaveExitCode(0);
  expect((await office.run(AFAR)).exitCode).toBe(0);
  expect(JSON.parse(office.read('everytest.lock')).programs['ssh -T -o BatchMode=yes box'].sha256).toHaveLength(64);
});

test('all commands of a list are asked about at once, and CI can use each', async ({ terminal, office }) => {
  const list = (...names: string[]) =>
    `office:\n  machines: { linux: [${names.join(', ')}] }\n  connection: { command: "ssh -T -o BatchMode=yes {name}" }\n`;
  office.write({ 'machines.yml': list('box', 'nobody') });
  await ask({ terminal, office }, 'y');
  await expect(terminal).toHaveExitCode(0);
  const said = await terminal.output();
  expect(said.match(/\[y\/N\]/g)).toHaveLength(1);
  expect(said).toContain('ssh -T -o BatchMode=yes box');
  expect(said).toContain('ssh -T -o BatchMode=yes nobody');
  const { programs } = JSON.parse(office.read('everytest.lock'));
  expect(Object.keys(programs)).toEqual(['ssh -T -o BatchMode=yes box', 'ssh -T -o BatchMode=yes nobody']);
  // The first is off now.
  office.write({ 'machines.yml': list('nobody', 'box') });
  expect((await office.run(AFAR, { CI: '1', XDG_CONFIG_HOME: `${office.folder}/nothing` })).exitCode).toBe(0);
});

test('a new plugin passes its checks, and is asked about again when it changes', async ({ terminal, office }) => {
  const made = await office.run(['plugin', 'new', 'connection', 'tools/tunnel.mjs']);
  expect(made.stdout).toContain('everytest plugin check ./tools/tunnel.mjs');
  const checked = await office.run(['plugin', 'check', './tools/tunnel.mjs']);
  expect(checked.stdout).not.toContain('✗');
  expect(checked.stdout.match(/✓/g)).toHaveLength(12);
  expect(checked.exitCode).toBe(0);

  office.write({ 'machines.yml': 'office:\n  connection: { plugin: ./tools/tunnel.mjs }\n' });
  await ask({ terminal, office }, 'y');
  await expect(terminal).toHaveExitCode(0);
  expect(JSON.parse(office.read('everytest.lock')).programs['./tools/tunnel.mjs']).toMatchObject({ version: '1.0.0' });
  // CI goes by the lock file alone.
  const elsewhere = { CI: '1', XDG_CONFIG_HOME: `${office.folder}/nothing` };
  expect((await office.run(AFAR, elsewhere)).exitCode).toBe(0);
  office.write({ 'tools/tunnel.mjs': office.read('tools/tunnel.mjs') + '\n// changed\n' });
  expect((await office.run(AFAR)).stderr).toContain('which is not the version in the lock file');
  expect((await office.run(AFAR, elsewhere)).stderr).toContain('is not what everytest.lock has a checksum of');
  await office.here('rm everytest.lock');
  expect((await office.run(AFAR, elsewhere)).stderr).toContain('is not in everytest.lock');
});

test('a plugin can be a folder, of which every file counts', async ({ terminal, office }) => {
  await office.run(['plugin', 'new', 'connection', 'tools/tunnel/plugin.mjs']);
  office.write({
    'tools/tunnel/lib/more.mjs': 'export {};\n',
    'tools/tunnel/plugin.mjs': office.read('tools/tunnel/plugin.mjs') + "\nawait import('./lib/more.mjs');\n",
    'machines.yml': 'office:\n  connection: { plugin: ./tools/tunnel }\n',
  });
  await ask({ terminal, office }, 'y');
  await expect(terminal).toHaveExitCode(0);
  const elsewhere = { CI: '1', XDG_CONFIG_HOME: `${office.folder}/nothing` };
  expect((await office.run(AFAR, elsewhere)).exitCode).toBe(0);
  // As when only some of it was copied.
  await office.here('rm tools/tunnel/lib/more.mjs');
  expect((await office.run(AFAR)).stderr).toContain('which is not the version in the lock file');
  expect((await office.run(AFAR, elsewhere)).stderr).toContain('is not what everytest.lock has a checksum of');
});

test('a plugin that answers `invalid` when it connects again ends the run at once', async ({ terminal, office }) => {
  await office.run(['plugin', 'new', 'connection', 'tools/tunnel.mjs']);
  const over = JSON.stringify(`${office.folder}/over`);
  const source = office.read('tools/tunnel.mjs');
  office.write({
    'tests/sums.spec.ts': counting(60, 100),
    'machines.yml': 'office:\n  connection: { plugin: ./tools/tunnel.mjs }\n',
    'tools/tunnel.mjs': source
      .replace(`import { spawn }`, () => `import { existsSync } from 'node:fs';\nimport { spawn }`)
      .replace(`open({ id, params }) {`, start => `${start}
    if (existsSync(${over})) throw failure('invalid', 'the 30 minutes of this machine are over');
    setInterval(() => existsSync(${over}) && process.exit(), 50);`),
  });
  await ask({ terminal, office }, 'y');
  await expect(terminal.getByText('line 5', { exact: true })).toBeVisible();
  await office.here(`touch ${over}`);
  await expect(terminal).toHaveExitCode(1);
  const said = await terminal.output();
  expect(said).toContain('the 30 minutes of this machine are over');
  expect(said).not.toContain('No connection to');
});

test('our own SSH plugin passes the same checks', async ({ office, host }) => {
  const { stdout, exitCode } = await office.run(['plugin', 'check', 'ssh', `host=${host}`]);
  expect(stdout).not.toContain('✗');
  expect(stdout.match(/✓/g)).toHaveLength(12);
  expect(exitCode).toBe(0);
});

test.describe('the checks find a plugin that', () => {
  // What is wrong with it, and which check says so.
  const cases: Record<string, [string, string, string]> = {
    'treats bytes as text': [`data: bytes.toString('base64')`, `data: Buffer.from(String(bytes)).toString('base64')`, 'passes on every byte as it is'],
    'never tells the end': [`child.on('close', (code, signal) => tell('ended', { code: code ?? 128 + constants.signals[signal] }));`, '', 'tells the end of a program'],
    'leaves programs behind': [`programs.get(session)?.child?.kill();`, '', 'ends the program when its session is closed'],
    'answers everything': [`throw failure('unsupported', \`unsupported action \${action}\`);`, 'return null;', 'refuses an action it does not know'],
    'keeps to itself what a program complained of': [
      `child.stderr.on('data', text => tell('said', { text: String(text) }));`,
      '',
      'says what a program complained of, and how it ended',
    ],
    'does not know how a killed program ended': [
      'code: code ?? 128 + constants.signals[signal]',
      'code',
      'says what a program complained of, and how it ended',
    ],
    // Only a lone byte: with more held back, the other checks wait for as long as the system cuts the stream into small pieces.
    'waits for more before it sends': [
      `child.stdout.on('data', bytes => tell('data', { data: bytes.toString('base64') }));`,
      `let kept = Buffer.alloc(0); child.stdout.on('data', bytes => { kept = Buffer.concat([kept, bytes]); if (kept.length < 2) return; tell('data', { data: kept.toString('base64') }); kept = Buffer.alloc(0); });`,
      'passes on a single byte at once',
    ],
  };
  for (const [name, [from, to, check]] of Object.entries(cases)) {
    test(name, async ({ office }) => {
      await office.run(['plugin', 'new', 'connection', 'tools/tunnel.mjs']);
      const source = office.read('tools/tunnel.mjs');
      expect(source).toContain(from);
      office.write({ 'tools/tunnel.mjs': source.replace(from, () => to) });
      const { stdout, exitCode } = await office.run(['plugin', 'check', './tools/tunnel.mjs']);
      expect(stdout).toContain(`✗ ${check}`);
      expect(exitCode).toBe(1);
    });
  }

  test('speaks another version', async ({ office }) => {
    await office.run(['plugin', 'new', 'connection', 'tools/tunnel.mjs']);
    office.write({ 'tools/tunnel.mjs': office.read('tools/tunnel.mjs').replace('protocol: 1', 'protocol: 9') });
    const { stderr } = await office.run(['plugin', 'check', './tools/tunnel.mjs']);
    expect(stderr).toContain('speaks version 9 of the protocol, and this EveryTest speaks 1. Update EveryTest');
  });
});
