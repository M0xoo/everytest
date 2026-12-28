import { join } from 'node:path';

const REPAIRED = 'answers a question';

export default {
  platform: 'terminal',
  name: 'Programs on a screen',
  tests: [
    'answers a question', 'types a password that is not shown', 'chooses from a menu', 'goes back up in a menu',
    'shows a failure in red', 'says its exit code', 'follows the size of the window', 'stops with control c',
  ],
  repaired: REPAIRED,
  /** What the programs wrote down that they were told. */
  effect: (lines) => lines('log'),
  prepare: () => ({ PROGRAMS: join(import.meta.dirname, 'programs') }),
  tools: [
    {
      name: 'EveryTest',
      folder: 'everytest',
      edit: { file: 'programs.spec.ts', right: "'Hello Ada'", wrong: "'Hello Eve'" },
      run: ({ everytest, report, atOnce, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'tui-test',
      version: '0.1.2',
      how: "Node's test runner, all in one process",
      folder: 'tui-test',
      edit: { file: 'programs.test.mjs', right: "'Hello Ada'", wrong: "'Hello Eve'" },
      run: ({ report, atOnce, only }) => ({
        command: [process.execPath, '--test', '--test-reporter=spec', '--test-reporter-destination=stdout',
          '--test-reporter=junit', `--test-reporter-destination=${join(report, 'report.xml')}`, ...(only ? [`--test-name-pattern=${REPAIRED}`] : []), 'programs.test.mjs'],
        env: { AT_ONCE: String(atOnce) },
      }),
    },
  ],
};
