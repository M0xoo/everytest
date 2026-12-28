// Runs the self-test of phones on real ones in AWS Device Farm: on one first, and on the others if that passed.
// usage: node selftest/android/farm/run.mjs <folder with package.zip and address.apk, from the workflow "Phone package">
//
// It takes the free minutes of the trial only. AWS has no switch for that, so nothing starts unless twice the minutes that
// all phones may take are left, nothing else in the account takes any, and the first phone was counted as free.
import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { text } from 'node:stream/consumers';
import { setTimeout as sleep } from 'node:timers/promises';

const PROJECT = 'everytest-phones';
const MAKERS = ['google', 'samsung', 'xiaomi', 'motorola'];
/** What AWS cuts a phone off after. */
const MINUTES = 10;
/** Waiting for a phone costs nothing, but nobody watches it for ever. */
const PATIENCE = 45 * 60_000;

const folder = process.argv[2];
if (!folder) {
  console.error('usage: node selftest/android/farm/run.mjs <folder with package.zip and address.apk>');
  process.exit(2);
}
const stopped = new AbortController();
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => stopped.abort(new Error(`stopped by ${signal}`)));

let project;
try {
  await main();
} catch (error) {
  console.error(`Error: ${stopped.signal.aborted ? stopped.signal.reason.message : error.message}`);
  process.exitCode = 1;
} finally {
  if (project) await endAll();
}

async function main() {
  const before = await freeMinutes(MAKERS.length);
  await nothingElseRuns();
  const phones = await choose();
  project = await ownProject();
  const app = await upload(join(folder, 'address.apk'), 'address.apk', 'ANDROID_APP');
  const testPackage = await upload(join(folder, 'package.zip'), 'package.zip', 'APPIUM_NODE_TEST_PACKAGE');
  const spec = await upload(join(import.meta.dirname, 'spec.yml'), 'spec.yml', 'APPIUM_NODE_TEST_SPEC');
  const test = { type: 'APPIUM_NODE', testPackageArn: testPackage, testSpecArn: spec };

  const [first, ...others] = phones;
  await run([first], app, test);
  await countedAsFree(before);
  if (!others.length) return;
  await freeMinutes(others.length);
  await nothingElseRuns();
  await run(others, app, test);
}

async function freeMinutes(phones) {
  const { accountSettings } = await aws('get-account-settings');
  const left = accountSettings.trialMinutes?.remaining ?? 0;
  const needed = 2 * MINUTES * phones;
  if (left < needed) throw new Error(`${left} free minutes are left, and ${needed} have to be: nothing was started`);
  console.log(`${left} free minutes are left, of which at most ${MINUTES * phones} are for tests`);
  return left;
}

async function nothingElseRuns() {
  for (const { arn, name } of (await aws('list-projects')).projects) {
    const { runs } = await aws('list-runs', { arn });
    const { remoteAccessSessions } = await aws('list-remote-access-sessions', { arn });
    if ([...runs, ...remoteAccessSessions].some(({ status }) => status !== 'COMPLETED')) {
      throw new Error(`the project ${name} uses phones right now, which takes free minutes too`);
    }
  }
}

/** One phone of every maker, with as many versions of Android as there are. */
async function choose() {
  const { devices } = await aws('list-devices', {
    filters: [
      { attribute: 'PLATFORM', operator: 'EQUALS', values: ['ANDROID'] },
      { attribute: 'DEVICE_TYPE', operator: 'EQUALS', values: ['PHYSICAL'] },
      { attribute: 'FLEET_TYPE', operator: 'EQUALS', values: ['PUBLIC'] },
      { attribute: 'OS_VERSION', operator: 'GREATER_THAN_OR_EQUALS', values: ['11'] },
    ],
  });
  const phones = [];
  for (const maker of MAKERS) {
    const found = devices
      .filter(({ manufacturer, availability }) => manufacturer.toLowerCase() === maker && /^(HIGHLY_)?AVAILABLE$/.test(availability))
      .sort((a, b) => parseFloat(b.os) - parseFloat(a.os));
    const phone = found.find(({ os }) => !phones.some((other) => parseInt(other.os) === parseInt(os))) ?? found[0];
    if (phone) phones.push(phone);
  }
  if (!phones.length) throw new Error('none of the phones is available now');
  return phones;
}

async function ownProject() {
  const { projects } = await aws('list-projects');
  const own = projects.find(({ name }) => name === PROJECT);
  return (own ?? (await aws('create-project', { name: PROJECT, defaultJobTimeoutMinutes: MINUTES })).project).arn;
}

async function upload(file, name, type) {
  const { upload } = await aws('create-upload', { projectArn: project, name, type, contentType: 'application/octet-stream' });
  const sent = await fetch(upload.url, {
    method: 'PUT',
    body: readFileSync(file),
    headers: { 'content-type': 'application/octet-stream' },
    signal: stopped.signal,
  });
  if (!sent.ok) throw new Error(`${name} was not taken: ${sent.status}`);
  for (;;) {
    const { status, message, metadata } = (await aws('get-upload', { arn: upload.arn })).upload;
    if (status === 'SUCCEEDED') return upload.arn;
    if (status === 'FAILED') throw new Error(`${name} is refused: ${message ?? metadata}`);
    await sleep(3_000, undefined, { signal: stopped.signal });
  }
}

async function run(phones, appArn, test) {
  const names = phones.map(({ name, os }) => `${name} (Android ${os})`).join(', ');
  console.log(`tests on ${names}`);
  const began = Date.now();
  let { run } = await aws('schedule-run', {
    projectArn: project,
    appArn,
    name: names.slice(0, 256),
    test,
    deviceSelectionConfiguration: {
      filters: [{ attribute: 'ARN', operator: 'IN', values: phones.map(({ arn }) => arn) }],
      maxDevices: phones.length,
    },
    configuration: { billingMethod: 'METERED' },
    executionConfiguration: { jobTimeoutMinutes: MINUTES, videoCapture: false },
  });
  while (run.status !== 'COMPLETED') {
    if (Date.now() - began > PATIENCE) throw new Error('the phones took too long');
    await sleep(10_000, undefined, { signal: stopped.signal });
    ({ run } = await aws('get-run', { arn: run.arn }));
  }
  const { jobs } = await aws('list-jobs', { arn: run.arn });
  for (const job of jobs) {
    console.log(`${job.result === 'PASSED' ? '✓' : '✗'} ${job.device.name} (Android ${job.device.os}): ${job.result}, ${job.deviceMinutes?.total ?? 0} minutes`);
    await keepOutput(job);
  }
  if (run.result !== 'PASSED') throw new Error(`the tests ended as ${run.result}; what they said is in ${join(folder, 'output')}`);
}

async function keepOutput(job) {
  const { artifacts } = await aws('list-artifacts', { arn: job.arn, type: 'FILE' });
  const place = join(folder, 'output', job.device.name.replace(/\W+/g, '-'));
  mkdirSync(place, { recursive: true });
  for (const [index, { name, extension, url }] of artifacts.entries()) {
    const answer = await fetch(url, { signal: stopped.signal });
    if (answer.ok) writeFileSync(join(place, `${index}-${name.replace(/\W+/g, '-')}.${extension}`), Buffer.from(await answer.arrayBuffer()));
  }
}

async function countedAsFree(before) {
  for (let tries = 0; tries < 10; tries++) {
    const { accountSettings } = await aws('get-account-settings');
    if (accountSettings.trialMinutes.remaining < before) return;
    await sleep(30_000, undefined, { signal: stopped.signal });
  }
  throw new Error('the first phone was not taken from the free minutes: the others are not started');
}

/** Ends what still runs in the project of this script, also what AWS started without an answer reaching us. */
async function endAll() {
  const running = async () => (await aws('list-runs', { arn: project })).runs.filter(({ status }) => status !== 'COMPLETED');
  try {
    for (const { arn } of await running()) await aws('stop-run', { arn });
    for (let tries = 0; (await running()).length; tries++) {
      if (tries === 60) throw new Error('they still run after 10 minutes');
      await sleep(10_000);
    }
    console.log('no phone is in use any more');
  } catch (error) {
    console.error(`Error: look at https://us-west-2.console.aws.amazon.com/devicefarm: ${error.message}`);
    process.exitCode = 1;
  }
}

async function aws(command, input = {}) {
  if (stopped.signal.aborted && !['list-runs', 'stop-run'].includes(command)) throw stopped.signal.reason;
  const given = ['devicefarm', command, '--region', 'us-west-2', '--output', 'json', '--cli-input-json', JSON.stringify(input)];
  // In a group of its own, so that Ctrl-C does not cut the answer that names what was started.
  const child = spawn('aws', given, { detached: true, stdio: ['ignore', 'pipe', 'pipe'] });
  const ended = new Promise((resolve, reject) => child.on('error', reject).on('close', resolve));
  const [said, complaint, code] = await Promise.all([text(child.stdout), text(child.stderr), ended]);
  if (code) throw new Error(`aws devicefarm ${command}: ${complaint.trim()}`);
  return said.trim() ? JSON.parse(said) : {};
}
