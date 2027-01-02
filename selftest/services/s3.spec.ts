// Object storage: a server that runs, and one in a container.
import { expect, test } from '../project';
import { checkWithout, provesMatchers } from './outside';
import { containers, gone, has, killed, leaks } from './shared';

const address = process.env.SELFTEST_S3;
const image = process.env.SELFTEST_S3_IMAGE ?? 'versity/versitygw:v1.12.0';

const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { s3Options: { ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ s3 }) => {
  await expect(s3.objects()).toHaveCount(0);
  await s3.put('a & b/ü 1+1.json', { of: i });
  await expect(s3.object('a & b/ü 1+1.json')).toHaveValue({ of: i });
  expect(await s3.objects('a & b/').keys()).toEqual(['a & b/ü 1+1.json']);
});
`;

const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ s3 }) => {
  await s3.put('mine', 'x');
  writeFileSync('open', '');
  await expect(s3.objects()).toHaveCount(2, { timeout: 50_000 });
});
`;

const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ s3, terminal }) => {
  const { origin, username, password, pathname } = new URL(await s3.address());
  const env = { AWS_ENDPOINT_URL: origin, AWS_ACCESS_KEY_ID: username, AWS_SECRET_ACCESS_KEY: password, AWS_REGION: 'us-east-1' };
  let waited = 0;
  for (let i = 0; i < 6; i++) {
    const write = terminal.exec(['sh', '-c', \`echo \${i} | aws s3 cp - s3:/\${pathname}/file; perl -MTime::HiRes=time -e 'print int(time * 1000)'\`], { env });
    await expect(s3.object('file')).toHaveValue(i + '\\n', { timeout: 20_000 });
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim().split('\\n').at(-1));
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(600);
});
`;

/** Asks the server that runs with Amazon's own client. */
async function aws(project, ...args: string[]) {
  const { origin, username, password } = new URL(address!);
  const env = { AWS_ENDPOINT_URL: origin, AWS_ACCESS_KEY_ID: username, AWS_SECRET_ACCESS_KEY: password, AWS_REGION: 'us-east-1' };
  const { stdout, stderr, exitCode } = await project.run(['aws', ...args], env);
  expect(exitCode, stderr).toBe(0);
  return stdout;
}

const buckets = async (project) => JSON.parse(await aws(project, 's3api', 'list-buckets', '--output', 'json')).Buckets.map(({ Name }) => Name).sort();

for (const [name, server] of [['a container', image], ['a server that runs', address]] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_S3 is not set');
      test.skip(server === image && !(await has(project, 'docker')), 'docker is not installed');
      project.write({ 'everytest.config.ts': config(`server: '${server}'`) });
    });

    test('gives every test a bucket of its own', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      const { said, exitCode } = await project.check();
      expect(said).toContain('24 passed');
      expect(exitCode).toBe(0);
    });

    test('sees at once what an app writes', async ({ project }) => {
      test.skip(!(await has(project, 'aws')), 'the AWS CLI is not installed');
      project.write({ 'a.spec.ts': WAITS });
      expect((await project.check()).said).toContain('1 passed');
    });
  });
}

test('a container goes away with a plugin that is killed', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  // That of the test before may still be going away.
  await gone(project, () => containers(project), 30_000);
  project.write({ 'everytest.config.ts': config(`server: '${image}'`), 'a.spec.ts': HOLDS });
  const run = killed(project, 'everytest-s3');
  await expect.poll(() => containers(project), { timeout: 60_000 }).not.toBe('');
  expect((await run).said).toContain('the s3 plugin failed');
  await gone(project, () => containers(project), 30_000);
});

test.describe('on a server that runs', () => {
  test.describe.configure({ mode: 'serial' });
  test.beforeEach(async ({ project }) => {
    test.skip(!address || !(await has(project, 'aws')), 'SELFTEST_S3 is not set, or the AWS CLI is not installed');
    project.write({ 'everytest.config.ts': config('server: process.env.SERVER') });
    project.env.SERVER = address!;
  });

  test('deletes its buckets, and no others', async ({ project }) => {
    await aws(project, 's3api', 'create-bucket', '--bucket', 'everytest-of-somebody');
    project.write({ 'a.spec.ts': ALONE });
    expect((await project.check()).said).toContain('24 passed');
    await expect.poll(() => buckets(project), { timeout: 20_000 }).toEqual(['everytest-of-somebody']);
    await aws(project, 's3api', 'delete-bucket', '--bucket', 'everytest-of-somebody');
  });

  test('does what each step asks for, as another client sees it', async ({ project }) => {
    const bucket = `steps-${Date.now()}`;
    await aws(project, 's3api', 'create-bucket', '--bucket', bucket);
    project.write({
      'everytest.config.ts': config(`url: process.env.SERVER + '/${bucket}', fresh: process.env.FRESH === '1'`),
      'letter.txt': 'Dear Ada',
      'a.spec.ts': `import { test } from 'everytest';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
const time = existsSync('time') ? Number(readFileSync('time', 'utf8')) + 1 : 1;
test('writes', async ({ s3 }) => {
  writeFileSync('time', String(time));
  await s3.put('n' + time, { n: 1 });
  await s3.put('page', '<h1>Shop</h1>', { type: 'text/html' });
  await s3.putFile('letter' + time, 'letter.txt');
});
`,
    });
    const state = async () => {
      const listed = JSON.parse((await aws(project, 's3api', 'list-objects-v2', '--bucket', bucket, '--output', 'json')) || '{}');
      const files: string[] = [];
      for (const { Key } of listed.Contents ?? []) {
        const { ContentType } = JSON.parse(await aws(project, 's3api', 'get-object', '--bucket', bucket, '--key', Key, 'got', '--output', 'json'));
        files.push(`${Key} ${ContentType} ${project.read('got')}`);
      }
      return files;
    };
    const begin = async () => {
      await aws(project, 's3', 'rm', '--recursive', `s3://${bucket}`);
      await project.run(['rm', '-f', 'time']);
    };
    const letter = (time: number) => `letter${time} application/octet-stream Dear Ada`;
    const n = (time: number) => `n${time} application/json {"n":1}`;
    const page = 'page text/html <h1>Shop</h1>';
    const passes = async (run: Promise<{ said: string }>) => expect((await run).said).toContain('1 passed');
    await begin();
    await passes(project.check());
    expect(await state()).toEqual([letter(1), n(1), page]);
    await passes(project.check());
    expect(await state()).toEqual([letter(1), letter(2), n(1), n(2), page]);
    project.env.FRESH = '1';
    await passes(checkWithout(project, 'everytest-s3', 'fresh'));
    expect(await state()).toHaveLength(7);
    await passes(project.check());
    expect(await state()).toEqual([letter(4), n(4), page]);
    for (const [step, left] of [['put', [letter(1)]], ['putFile', [n(1), page]]] as const) {
      await begin();
      await passes(checkWithout(project, 'everytest-s3', step));
      expect(await state(), step).toEqual(left);
    }
    await aws(project, 's3', 'rb', '--force', `s3://${bucket}`);
  });

  test('never shows a secret', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('fails', async ({ s3, terminal }) => {
  await s3.put('mine', 'x');
  await terminal.run('echo "$URL" | wc -c', { env: { URL: await s3.address() } });
  await expect(terminal).toHaveExitCode(0);
  await expect(s3.object('yours')).toExist({ timeout: 100 });
});
test('cannot start', async ({ s3, terminal }) => {
  await terminal.run(['no-such-program', await s3.address()]);
});
`,
    });
    project.edit('everytest.config.ts', 'use: {', "use: { trace: 'on',");
    const { said } = await project.check('--reporter', 'list,json');
    expect(said).toContain('2 failed');
    expect(said).toContain(':***@');
    expect(said).toContain('nothing; there is');
    expect(said).not.toContain(password);
    expect(await leaks(project, password)).toBe(0);
  });

  test('says where it is not, without the secret', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({ 'a.spec.ts': ALONE });
    project.env.SERVER = address!.replace(':9100', ':1');
    const nowhere = (await project.check('-g', 'test 10')).said;
    expect(nowhere).toContain('no connection to 127.0.0.1:1');
    expect(nowhere).not.toContain(password);
    project.env.SERVER = address!.replace(password, 'wrong-word');
    const refused = await project.check('-g', 'test 10');
    expect(refused.exitCode).not.toBe(0);
    expect(refused.said).toContain('1 failed');
    expect(refused.said).not.toContain('wrong-word');
  });
});

test('fails what is not so', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`) });
  await provesMatchers(project, 'everytest-s3', 's3', "await s3.put('a/n', { n: 1, to: 'ada' }); await s3.put('a/page', 'paid');", [
    "expect(s3.object('none')).toExist(SOON)",
    "expect(s3.object('a/n')).not.toExist(SOON)",
    "expect(s3.object('a/n')).toHaveValue({ n: 1 }, SOON)",
    "expect(s3.object('a/page')).toHaveValue(/^aid/, SOON)",
    "expect(s3.object('a/page')).not.toHaveValue('paid', SOON)",
    "expect(s3.objects()).toHaveCount(1, SOON)",
    "expect(s3.objects('b/')).toHaveCount(2, SOON)",
    "expect(s3.objects('a/')).not.toHaveCount(2, SOON)",
    "expect(s3.objects(undefined)).toHaveCount(2, SOON)",
    "expect(s3.object('none')).toHaveValue(undefined, SOON)",
  ]);
});
