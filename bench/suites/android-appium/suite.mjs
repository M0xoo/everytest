import { spawn } from 'node:child_process';
import android from '../android/suite.mjs';

const theirs = { ...android.tools.find(({ name }) => name === 'Appium'), folder: '../android/appium' };
const PORT = '4733';
let binary;
let server;

/** The tests that were written for Appium, as they are, against its server and against ours. */
const suite = (name, how, env) => ({
  ...android,
  name,
  async prepare({ tools, must }) {
    const us = tools.find((tool) => tool.binary);
    binary = us.binary;
    must('npm', ['install', '--ignore-scripts', '--no-audit', '--no-fund', '--no-package-lock'], us.at);
    return android.prepare({ tools, must });
  },
  /** Ours keeps the phone for its next session, so it ends before the other one gets it. */
  async free() {
    if (server?.exitCode === null) await new Promise((done) => server.once('exit', done).kill('SIGINT'));
    android.free();
    server = spawn(binary, ['appium', '--port', PORT], { stdio: 'ignore' });
  },
  end() {
    server?.kill('SIGINT');
    android.end();
  },
  tools: [
    {
      ...theirs,
      name: 'EveryTest',
      version: undefined,
      how: undefined,
      run: (options) => {
        const { command, env: own } = theirs.run(options);
        return { command, env: { ...own, ...env, SERVER: JSON.stringify([options.everytest, 'appium']), ...(options.warm && { PORT }) } };
      },
    },
    { ...theirs, how, run: (options) => ({ command: theirs.run(options).command, env: { ...theirs.run(options).env, ...env } }) },
  ],
});

export const usual = suite(
  'Tests for Appium, its usual settings',
  'UiAutomator2 driver 10.13.0 as it is set up, Mocha, one session for all tests, its server kept running for later runs',
  { IDLE: '1' },
);
export default suite('Tests for Appium', theirs.how, {});
