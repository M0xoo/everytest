import { join } from 'node:path';

const REPAIRED = 'adds a todo';

export default {
  platform: 'terminal',
  name: 'Commands',
  tests: [
    'adds a todo', 'lists what was added', 'reads todos from its input', 'says that a title is missing',
    'keeps its output apart from its errors', 'writes a file', 'reads a variable', 'works through a pipe',
  ],
  copies: 25,
  repaired: REPAIRED,
  /** What the program wrote down that it was told, and what was in its list then. */
  effect: (lines) => lines('log'),
  prepare({ tools, must, work }) {
    // Bats leaves running files and tests at once to GNU parallel.
    if (tools.some(({ name }) => name === 'bats')) must('sudo', ['apt-get', 'install', '-qy', 'parallel'], work);
    return { PATH: `${join(import.meta.dirname, 'programs')}:${process.env.PATH}` };
  },
  tools: [
    {
      name: 'EveryTest',
      folder: 'everytest',
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'commands.spec.ts', right: "'added 1\\n'", wrong: "'added 2\\n'" },
      run: ({ everytest, report, atOnce, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'bats',
      version: '1.13.0',
      how: 'with GNU parallel when tests run at once',
      folder: 'bats',
      repeat: { files: /\.bats$/ },
      edit: { file: 'commands.bats', right: '= "added 1" ]', wrong: '= "added 2" ]' },
      run: ({ at, report, atOnce, only }) => ({
        command: [join(at, 'node_modules/.bin/bats'), ...(atOnce > 1 ? ['--jobs', String(atOnce)] : []), '--report-formatter', 'junit', '--output', report,
          ...(only ? ['--filter', REPAIRED] : []), '.'],
      }),
    },
  ],
};
