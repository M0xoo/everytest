// What the script for real phones asks of AWS, answered by a stand-in: minutes that cost something must not be possible.
import { chmodSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { join } from 'node:path';
import { type Project, expect, test as base } from '../project';

type Farm = { left?: number; result?: string; counted?: boolean; busy?: boolean; endless?: boolean };

const AWS = `#!/usr/bin/env node
const fs = require('node:fs');
const farm = JSON.parse(fs.readFileSync(__dirname + '/farm.json', 'utf8'));
const command = process.argv[3];
const input = JSON.parse(process.argv.at(-1));
const calls = fs.existsSync(__dirname + '/calls') ? fs.readFileSync(__dirname + '/calls', 'utf8').trim().split('\\n').map((line) => JSON.parse(line)) : [];
fs.appendFileSync(__dirname + '/calls', JSON.stringify({ command, input }) + '\\n');
const started = calls.filter((call) => call.command === 'schedule-run').length;
const isOver = !farm.endless || calls.some((call) => call.command === 'stop-run');
const run = (index) => ({ arn: 'run-' + index, status: isOver ? 'COMPLETED' : 'RUNNING', result: farm.result });
const device = (manufacturer, os) => ({ arn: 'phone-' + manufacturer + os, name: manufacturer + ' phone', manufacturer, os, availability: 'AVAILABLE' });
const answers = {
  'get-account-settings': () => ({ accountSettings: { trialMinutes: { remaining: farm.left - (farm.counted ? started * 5 : 0) } } }),
  'list-projects': () => ({ projects: [{ arn: 'other', name: 'other' }, { arn: 'own', name: 'everytest-phones' }] }),
  'list-runs': () => ({ runs: input.arn === 'own' ? Array.from({ length: started }, (_, index) => run(index)) : [{ arn: 'theirs', status: farm.busy ? 'RUNNING' : 'COMPLETED' }] }),
  'list-remote-access-sessions': () => ({ remoteAccessSessions: [] }),
  'list-devices': () => ({ devices: [device('Google', '16'), device('Samsung', '16'), device('Samsung', '14'), device('Xiaomi', '13'), device('Sony', '12')] }),
  'create-upload': () => ({ upload: { arn: 'upload-' + input.name, url: farm.url } }),
  'get-upload': () => ({ upload: { arn: input.arn, status: 'SUCCEEDED' } }),
  'schedule-run': () => ({ run: run(started) }),
  'get-run': () => ({ run: run(0) }),
  'stop-run': () => ({}),
  'list-jobs': () => ({ jobs: [{ arn: 'job', result: farm.result, device: device('Google', '16'), deviceMinutes: { total: 5 } }] }),
  'list-artifacts': () => ({ artifacts: [{ name: 'log', extension: 'txt', url: farm.url }] }),
};
console.log(JSON.stringify(answers[command]()));
`;

class Phones {
  constructor(private project: Project, private url: string) {}

  prepare(farm: Farm) {
    this.project.write({
      'bin/aws': AWS,
      'bin/farm.json': JSON.stringify({ left: 1000, result: 'PASSED', counted: true, url: this.url, ...farm }),
      'given/package.zip': 'package',
      'given/address.apk': 'app',
    });
    chmodSync(this.project.at('bin/aws'), 0o755);
    this.project.env.PATH = `${this.project.at('bin')}:${process.env.PATH}`;
  }

  run() {
    return this.project.run(['node', join(import.meta.dirname, 'farm/run.mjs'), this.project.at('given')]);
  }

  asked(command: string) {
    const calls = this.project.read('bin/calls').trim().split('\n').map((line) => JSON.parse(line));
    return calls.filter((call) => call.command === command).map((call) => call.input);
  }
}

const test = base.extend<{ phones: Phones }>({
  phones: async ({ project }, use) => {
    const server = createServer((request, response) => {
      request.resume();
      request.on('end', () => response.end('what the tests said'));
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', () => resolve()));
    await use(new Phones(project, `http://127.0.0.1:${(server.address() as AddressInfo).port}/`));
    await new Promise((resolve) => server.close(resolve));
  },
});

test('one real phone first, then one of every other maker, all cut off after ten minutes', async ({ phones }) => {
  phones.prepare({});
  const { exitCode, said } = await phones.run();
  expect(said).toContain('no phone is in use any more');
  expect(exitCode).toBe(0);
  const runs = phones.asked('schedule-run');
  expect(runs.map((run) => run.deviceSelectionConfiguration.filters[0].values)).toEqual([['phone-Google16'], ['phone-Samsung14', 'phone-Xiaomi13']]);
  for (const run of runs) expect(run.executionConfiguration.jobTimeoutMinutes).toBe(10);
  expect(JSON.stringify(phones.asked('list-devices'))).toContain('PHYSICAL');
});

for (const [name, farm, says] of [
  ['too few free minutes are left', { left: 79 }, '80 have to be'],
  ['the trial is over', { left: 0 }, '80 have to be'],
  ['something else uses phones', { busy: true }, 'takes free minutes too'],
] as [string, Farm, string][]) {
  test(`starts nothing if ${name}`, async ({ phones }) => {
    phones.prepare(farm);
    const { exitCode, said } = await phones.run();
    expect(said).toContain(says);
    expect(exitCode).toBe(1);
    expect(phones.asked('schedule-run')).toEqual([]);
    expect(phones.asked('create-upload')).toEqual([]);
  });
}

test('the others are not started if the first one fails', async ({ phones, project }) => {
  phones.prepare({ result: 'FAILED' });
  const { exitCode, said } = await phones.run();
  expect(said).toContain('the tests ended as FAILED');
  expect(exitCode).toBe(1);
  expect(phones.asked('schedule-run')).toHaveLength(1);
  expect(project.read('given/output/Google-phone/0-log.txt')).toBe('what the tests said');
});

test('ends what runs when it is stopped itself', async ({ phones, project }) => {
  phones.prepare({ endless: true });
  const script = join(import.meta.dirname, 'farm/run.mjs');
  const { said } = await project.run(['bash', '-c', `node ${script} given > log 2>&1 & run=$!
    until grep -q schedule-run bin/calls 2> /dev/null; do sleep 0.2; done
    kill -INT $run; wait $run; echo "code $?"; cat log`]);
  expect(said).toContain('code 1');
  expect(said).toContain('stopped by SIGINT');
  expect(said).toContain('no phone is in use any more');
  expect(phones.asked('stop-run')).toEqual([{ arn: 'run-0' }]);
});
