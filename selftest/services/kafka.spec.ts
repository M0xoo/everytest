// Kafka: brokers in containers, and one that runs.
import { expect, test } from '../project';
import { checkWithout, provesMatchers } from './outside';
import { containers, gone, has, killed } from './shared';

const address = process.env.SELFTEST_KAFKA;
const image = process.env.SELFTEST_KAFKA_IMAGE ?? 'apache/kafka-native:4.4.0';

const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { kafkaOptions: { ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ kafka }) => {
  await expect(kafka.topic('jobs')).toBeEmpty();
  await kafka.send('jobs', { of: i });
  await expect(kafka.topic('jobs')).toHaveMessages([{ of: i }]);
});
`;

const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ kafka }) => {
  await kafka.createTopic('jobs');
  writeFileSync('open', '');
  await expect(kafka.topic('jobs')).toHaveCount(1, { timeout: 50_000 });
});
`;

const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ kafka, terminal }) => {
  await kafka.createTopic('waits', 3);
  const env = { BROKER: await kafka.address() };
  let waited = 0;
  for (let i = 0; i < 9; i++) {
    const write = terminal.exec(['sh', '-c', \`sleep 0.1; echo '{"n":\${i}}' | kcat -P -b "$BROKER" -t waits -p \${i % 3}; perl -MTime::HiRes=time -e 'print int(time * 1000)'\`], { env });
    await expect(kafka.topic('waits')).toContainMessage({ n: i });
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim());
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(900);
});
`;

const GROUP = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'serial' });
for (const n of [1, 2]) test('group ' + n, async ({ kafka, terminal }) => {
  await kafka.send('mails', { n });
  const got = await terminal.exec(['timeout', '30', 'kcat', '-b', await kafka.address(), '-X', 'auto.offset.reset=earliest', '-c', '1', '-G', 'workers', 'mails']);
  expect(got.stdout).toContain('{"n":' + n + '}');
});
`;

for (const [name, options, server] of [
  ['a container', `server: '${image}'`, true],
  ['a broker that runs', `url: '${address}'`, address],
] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_KAFKA is not set');
      test.skip(server === true && !(await has(project, 'docker')), 'docker is not installed');
      project.write({ 'everytest.config.ts': config(options) });
    });

    test('shows a test only its own messages', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      const { said, exitCode } = await project.check();
      expect(said).toContain('24 passed');
      expect(exitCode).toBe(0);
    });

    test('sees at once what an app sends', async ({ project }) => {
      project.write({ 'a.spec.ts': WAITS.replaceAll('waits', `waits_${Date.now()}`) });
      expect((await project.check()).said).toContain('1 passed');
    });
  });
}

test('a group begins anew in the next test', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`), 'a.spec.ts': GROUP });
  expect((await project.check()).said).toContain('2 passed');
});

test('a container goes away with a plugin that is killed', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  // Those of the test before may still be going away.
  await gone(project, () => containers(project), 30_000);
  project.write({ 'everytest.config.ts': config(`server: '${image}'`), 'a.spec.ts': HOLDS });
  const run = killed(project, 'everytest-kafka');
  await expect.poll(() => containers(project), { timeout: 60_000 }).not.toBe('');
  expect((await run).said).toContain('the kafka plugin failed');
  await gone(project, () => containers(project), 30_000);
});

test('does what each step asks for, as another client sees it', async ({ project }) => {
  test.skip(!address, 'SELFTEST_KAFKA is not set');
  project.write({
    'everytest.config.ts': config(`url: '${address}'`),
    'a.spec.ts': `import { test } from 'everytest';
const { TOPIC } = process.env;
test('sends', async ({ kafka }) => {
  for (let time = 0; time < 2; time++) {
    await kafka.createTopic(TOPIC + '_jobs' + time, 3);
    await kafka.send(TOPIC, { n: 1 });
    await kafka.send(TOPIC, 'paid', { key: 'ada' });
  }
});
`,
  });
  const kcat = async (...args: string[]) => {
    const { stdout, stderr, exitCode } = await project.run(['kcat', '-b', address!, ...args]);
    expect(exitCode, stderr).toBe(0);
    return stdout;
  };
  // What is there after a run: how many partitions the new topics have, and the messages with their keys.
  const outside = async (check: () => Promise<{ said: string }>) => {
    const topic = `steps_${Date.now()}`;
    project.env.TOPIC = topic;
    expect((await check()).said).toContain('1 passed');
    const topics = JSON.parse(await kcat('-L', '-J')).topics.filter((known) => known.topic.startsWith(topic));
    const messages = topics.some((known) => known.topic === topic) ? await kcat('-C', '-e', '-q', '-o', 'beginning', '-t', topic, '-f', '%k %s\n') : '';
    const made = topics.filter((known) => known.topic !== topic).map((known) => `${known.topic.slice(topic.length)} ${known.partitions.length}`);
    return { made: made.sort(), messages: messages.trim() };
  };
  const messages = '{"n":1}\nada paid\n {"n":1}\nada paid';
  expect(await outside(() => project.check())).toEqual({ made: ['_jobs0 3', '_jobs1 3'], messages });
  expect(await outside(() => checkWithout(project, 'everytest-kafka', 'createTopic'))).toEqual({ made: [], messages });
  expect((await outside(() => checkWithout(project, 'everytest-kafka', 'send'))).messages).toBe('');
});

test('says what is wrong', async ({ project }) => {
  project.write({ 'everytest.config.ts': config("url: 'localhost:1'"), 'a.spec.ts': ALONE });
  expect((await project.check('-g', 'test 10')).said).toContain('no connection to localhost:1');
  project.write({ 'everytest.config.ts': config('') });
  expect((await project.check('-g', 'test 10')).said).toContain("kafkaOptions need a server, such as 'apache/kafka-native:4.4.0', or a url");
});

test('fails what is not so', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`) });
  await provesMatchers(project, 'everytest-kafka', 'kafka', "await kafka.createTopic('none'); await kafka.send('jobs', { n: 1, to: 'ada' }); await kafka.send('jobs', 'paid');", [
    "expect(kafka.topic('jobs')).toHaveCount(1, SOON)",
    "expect(kafka.topic('jobs')).not.toHaveCount(2, SOON)",
    "expect(kafka.topic('jobs')).toBeEmpty(SOON)",
    "expect(kafka.topic('none')).not.toBeEmpty(SOON)",
    "expect(kafka.topic('jobs')).toHaveMessages([{ n: 1 }], SOON)",
    "expect(kafka.topic('jobs')).toHaveMessages(['paid', { n: 1 }], SOON)",
    "expect(kafka.topic('jobs')).not.toHaveMessages([{ n: 1 }, 'paid'], SOON)",
    "expect(kafka.topic('jobs')).toContainMessage({ n: 1, to: 'bob' }, SOON)",
    "expect(kafka.topic('jobs')).toContainMessage('pai', SOON)",
    "expect(kafka.topic('jobs')).toContainMessage(/^aid/, SOON)",
    "expect(kafka.topic('jobs')).not.toContainMessage({ n: 1 }, SOON)",
    "expect(kafka.topic('jobs')).toContainMessage({ to: undefined }, SOON)",
    "expect(kafka.topic('jobs', undefined)).toHaveCount(2, SOON)",
  ]);
});
