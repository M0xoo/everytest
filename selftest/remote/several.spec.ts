// One run on several machines at once: the same as on one, also when one of them is lost.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { machines } from './machines.mjs';
import { test, expect, type Office } from './office';

const SEVERAL = ['check', '--on', 'office', '--machines', '3', '--no-session', '--reporter', 'json,line'];

/** Every test says in `did` that it ran, and on which machine. */
function shop(office: Office, more = '') {
  const did = join(office.folder, 'did');
  writeFileSync(did, '');
  const helper = `import { appendFileSync } from 'node:fs';
import { test, expect } from 'everytest';
export { test, expect };
export const did = (what: string) => appendFileSync('${did}', \`\${process.cwd().split('/everytest/')[0].split('/').pop()} \${what}\\n\`);
export const pause = (time: number) => new Promise(done => setTimeout(done, time));
`;
  const file = (name: string) => `import { test, expect, did, pause } from './helper';
for (let index = 0; index < 6; index++) {
  test('${name} ' + index, async ({}, testInfo) => {
    did('${name} ' + index);
    await pause(150);
    await testInfo.attach('note', { body: '${name} ' + index, contentType: 'text/plain' });
    await testInfo.attach('file', { path: testInfo.file });
    console.log('said by ${name} ' + index);
  });
}
`;
  office.write({
    'everytest.config.ts': `import { defineConfig } from 'everytest';
export default defineConfig({ testDir: 'tests', workers: 2, retries: 1, fullyParallel: true, projects: [
  { name: 'setup', testMatch: 'setup.ts', teardown: 'cleanup' },
  { name: 'cleanup', testMatch: 'cleanup.ts' },
  { name: 'shop', dependencies: ['setup'] },
] });\n`,
    'tests/helper.ts': helper,
    'tests/setup.ts': `import { test, did } from './helper';\ntest('sets up', () => did('setup'));\n`,
    'tests/cleanup.ts': `import { test, did } from './helper';\ntest('cleans up', () => did('cleanup'));\n`,
    'tests/sums.spec.ts': file('sums'),
    'tests/cart.spec.ts': file('cart'),
    'tests/pay.spec.ts': `import { test, expect, did } from './helper';
test.describe.serial('in order', () => {
  test('fills', () => did('fills'));
  test('pays the second time', ({}, testInfo) => { did('pays'); expect(testInfo.retry).toBe(1); });
  test('thanks', () => did('thanks'));
});
test('is broken', async ({}, testInfo) => {
  did('broken');
  testInfo.annotations.push({ type: 'why', description: 'on purpose' });
  expect(1).toBe(2);
});
test.skip('is skipped', () => {});
${more}`,
  });
  return () => readFileSync(did, 'utf8').trim().split('\n').map(line => line.split(' ')).map(([machine, ...what]) => ({ machine, what: what.join(' ') }));
}

/** What a report says of every try, without what differs in any two runs. */
function tries(text: string) {
  const found: Record<string, unknown> = {};
  const visit = (suite: any, path: string) => {
    for (const inner of suite.suites ?? []) visit(inner, `${path} › ${inner.title}`);
    for (const spec of suite.specs ?? []) {
      for (const { projectName, status, results } of spec.tests) {
        found[`${projectName}${path} › ${spec.title}`] = [status, results.map((result: any) => ({
          status: result.status,
          retry: result.retry,
          errors: result.errors.map((error: any) => error.message.split('\n')[0]),
          said: result.stdout,
          annotations: result.annotations,
          attachments: result.attachments.map(({ name, contentType, body }: any) => [name, contentType, body]),
        }))];
      }
    }
  };
  visit(JSON.parse(text.slice(text.indexOf('{\n'))), '');
  return found;
}

test.beforeEach(({ office }) => {
  test.skip(!!process.env.SELFTEST_SSH_CONFIG, 'the machines are folders of this one');
  office.write(machines(office.folder, ['one', 'two', 'three', 'four']));
});

test('the tests are shared, and the report is that of one machine', async ({ office }) => {
  const did = shop(office);
  const env = { CI: '1' };
  const report = (name: string) => ({ ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: join(office.folder, name) });
  const alone = await office.run(['check', '--no-session', '--reporter', 'json,line'], report('alone.json'));
  const ranAlone = did().map(({ what }) => what);
  writeFileSync(join(office.folder, 'did'), '');
  const shared = await office.run(SEVERAL, report('shared.json'));
  const ran = did();
  expect(shared.exitCode, shared.stderr).toBe(alone.exitCode);
  expect(shared.stderr).toContain('Running on one, two, three\n');
  const read = (name: string) => tries(readFileSync(join(office.folder, name), 'utf8'));
  expect(read('shared.json')).toEqual(read('alone.json'));
  // Every test ran as often as on one machine, and what all need ran on each.
  const isShared = (what: string) => !['setup', 'cleanup'].includes(what);
  expect(ran.map(({ what }) => what).filter(isShared).sort()).toEqual(ranAlone.filter(isShared).sort());
  const on = (what: string) => ran.filter(one => one.what === what).map(({ machine }) => machine).sort();
  expect(on('setup')).toEqual(['one', 'three', 'two']);
  expect(on('cleanup')).toEqual(['one', 'three', 'two']);
  expect(new Set(ran.filter(({ what }) => isShared(what)).map(({ machine }) => machine)).size).toBe(3);
});

test('a single test runs on one machine, and carries on there', async ({ office }) => {
  const did = join(office.folder, 'did');
  const steps = (last: string) => `import { appendFileSync } from 'node:fs';
import { test, expect } from 'everytest';
test('takes steps', async ({ terminal }) => {
  appendFileSync('${did}', process.cwd().split('/everytest/')[0].split('/').pop() + '\\n');
  await terminal.exec('sleep 2');
  expect(1).toBe(${last});
});
test('is another', () => {});
`;
  // Nothing waits in CI, so the commands of the machines are ones that somebody agreed to.
  const { programs } = JSON.parse(readFileSync(join(office.folder, 'shop/everytest.lock'), 'utf8'));
  const settings = join(office.folder, 'settings');
  mkdirSync(join(settings, 'everytest'), { recursive: true });
  writeFileSync(join(settings, 'everytest/agreed.json'), JSON.stringify({ checksums: Object.values<any>(programs).map(({ sha256 }) => sha256) }));
  const run = () => office.run(['check', 'tests/steps.spec.ts:3', '--on', 'office', '--machines', '3'], { XDG_CONFIG_HOME: settings });
  office.write({ 'tests/steps.spec.ts': steps('2') });
  const failed = await run();
  expect(failed.exitCode, failed.stderr).toBe(1);
  expect(failed.stderr).toContain('Running on one, as it is a single test\n');
  expect(readFileSync(did, 'utf8')).toBe('one\n');
  office.write({ 'tests/steps.spec.ts': steps('1') });
  const fixed = await run();
  expect(fixed.stdout, fixed.stderr).toContain('Carried on from where the test stopped');
  expect(fixed.exitCode).toBe(0);
  // Once it gets to the end, it runs from the start as well.
  expect(readFileSync(did, 'utf8')).toBe('one\none\n');
});

test('another machine runs what a lost one had', async ({ office }) => {
  // The first test on `two` ends its machine: everything there, and every way to it.
  const did = shop(office, `test('ends a machine', async () => {
  const { existsSync, writeFileSync } = await import('node:fs');
  const { execFileSync } = await import('node:child_process');
  did('ends');
  const [folder, own] = [${JSON.stringify(office.folder)}, process.cwd().split('/everytest/')[0].split('/').pop()];
  if (!existsSync(folder + '/ended')) {
    writeFileSync(folder + '/ended', own!);
    writeFileSync(folder + '/' + own + '.gone', '');
    // From outside, as pkill spares those that it was started by.
    execFileSync('/bin/sh', ['-c', '(sleep 0.3; pkill -KILL -f "^' + folder + '/' + own + '/") > /dev/null 2>&1 &']);
    await new Promise(done => setTimeout(done, 20_000));
  }
});
`);
  const file = join(office.folder, 'shared.json');
  const { exitCode, stderr } = await office.run(SEVERAL, { CI: '1', PLAYWRIGHT_JSON_OUTPUT_NAME: file });
  const ended = readFileSync(join(office.folder, 'ended'), 'utf8');
  expect(stderr).toMatch(new RegExp(`! ${ended} is gone: .*\\bruns? on`));
  const found = tries(readFileSync(file, 'utf8')) as Record<string, [string, unknown[]]>;
  const statuses = Object.entries(found).map(([name, [status]]) => `${name.split(' › ').pop()}: ${status}`);
  const expected = ['sums', 'cart'].flatMap(name => Array.from({ length: 6 }, (_, index) => `${name} ${index}: expected`));
  expected.push('sets up: expected', 'cleans up: expected', 'fills: expected', 'pays the second time: flaky', 'thanks: expected');
  expected.push('is broken: unexpected', 'is skipped: skipped', 'ends a machine: expected');
  expect(statuses.sort()).toEqual(expected.sort());
  expect(did().filter(({ what }) => what === 'ends').length).toBe(2);
  expect(exitCode).toBe(1);
});

test('a machine that does not answer is replaced by the next one', async ({ office }) => {
  shop(office);
  writeFileSync(join(office.folder, 'two.gone'), '');
  const { stderr, exitCode } = await office.run([...SEVERAL, 'sums'], { CI: '1' });
  expect(stderr).toContain('two does not answer');
  expect(stderr).toContain('Running on one, three, four\n');
  expect(exitCode, stderr).toBe(0);
  const more = await office.run(['check', '--on', 'office', '--machines', '5'], { CI: '1' });
  expect(more.stderr).toContain('"office" names 4 machines, and not 5');
});

test('a file that every machine writes comes from one of them, and the run says so', async ({ office }) => {
  office.write({
    'tests/sums.spec.ts': `import { appendFileSync, writeFileSync } from 'node:fs';
import { test } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let index = 0; index < 9; index++) test('writes ' + index, async () => {
  appendFileSync('all.txt', index + '\\n');
  writeFileSync('own-' + index + '.txt', 'x');
  await new Promise(done => setTimeout(done, 300));
});
`,
    'everytest.config.ts': `import { defineConfig } from 'everytest';\nexport default defineConfig({ testDir: 'tests', workers: 1 });\n`,
  });
  const { stderr, exitCode } = await office.run(SEVERAL, { CI: '1' });
  expect(exitCode, stderr).toBe(0);
  for (let index = 0; index < 9; index++) expect(office.has(`own-${index}.txt`)).toBe(true);
  expect(stderr.match(/! Not brought back from \w+, as another machine changed them differently: all\.txt\n/g)).toHaveLength(2);
});

test('the page of the report has the pictures of every machine', async ({ office }) => {
  office.write({
    'tests/sums.spec.ts': `import { writeFileSync } from 'node:fs';
import { test } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let index = 0; index < 9; index++) test('draws ' + index, async ({}, testInfo) => {
  const path = testInfo.outputPath('drawn.svg');
  writeFileSync(path, '<svg xmlns="http://www.w3.org/2000/svg"><!-- ' + index + ' --></svg>');
  testInfo.attachments.push({ name: 'drawn', path, contentType: 'image/svg+xml' });
  await new Promise(done => setTimeout(done, 300));
});
`,
    'everytest.config.ts': `import { defineConfig } from 'everytest';\nexport default defineConfig({ testDir: 'tests', workers: 1 });\n`,
  });
  const { stdout, exitCode } = await office.run([...SEVERAL.slice(0, -1), 'line,html'], { CI: '1' });
  expect(exitCode, stdout).toBe(0);
  const pictures = (await office.here('cat playwright-report/data/*.svg')).match(/<!-- \d/g)!.map(text => text.at(-1)).sort();
  expect(pictures).toEqual([...'012345678']);
});

test('no more tests begin after as many failures as are allowed', async ({ office }) => {
  const did = shop(office, `for (let index = 0; index < 40; index++) test('slow ' + index, async () => { did('slow'); await pause(300); });
`.replace('pause', '((time: number) => new Promise(done => setTimeout(done, time)))'));
  const { exitCode } = await office.run([...SEVERAL, '-x', '--retries', '0'], { CI: '1' });
  expect(exitCode).toBe(1);
  expect(did().some(({ what }) => what === 'pays')).toBe(true);
  expect(did().filter(({ what }) => what === 'slow').length).toBeLessThan(40);
});

test('a service starts on every machine, and not here', async ({ office }) => {
  const did = shop(office);
  const store = `import { appendFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
const results = { hello: { name: 'store', version: '1.0.0', protocol: 1, kinds: [], options: [], actions: [{ name: 'address', description: 'Where it is', kind: 'read' }] }, open: 1, call: 'store://127.0.0.1:1' };
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method } = JSON.parse(line);
  if (method === 'open') appendFileSync('${join(office.folder, 'did')}', process.cwd().split('/everytest/')[0].split('/').pop() + ' store\\n');
  process.stdout.write(JSON.stringify({ id, result: results[method] ?? null }) + '\\n');
}
`;
  const lock = JSON.parse(await office.here('cat everytest.lock'));
  lock.programs['./store.mjs'] = { sha256: createHash('sha256').update(store).digest('hex') };
  office.write({
    'store.mjs': store,
    'everytest.yml': 'sandbox:\n  services:\n    store: { plugin: ./store.mjs }\n',
    'everytest.lock': JSON.stringify(lock),
  });
  const { stderr } = await office.run(SEVERAL, { CI: '1' });
  expect(did().filter(({ what }) => what === 'store').map(({ machine }) => machine).sort(), stderr).toEqual(['one', 'three', 'two']);
});
