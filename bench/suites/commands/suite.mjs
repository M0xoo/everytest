import { join } from 'node:path';

const REPAIRED = 'counts the lines';

export default {
  platform: 'terminal',
  name: 'Commands',
  tests: [
    'counts the lines', 'sorts what it is given', 'says what is wrong', 'keeps its output apart from its errors',
    'writes a file', 'reads a variable', 'finds nothing', 'works through a pipe',
  ],
  repaired: REPAIRED,
  prepare({ tools, must, work }) {
    // Bats leaves running files and tests at once to GNU parallel.
    if (tools.some(({ name }) => name === 'bats')) must('sudo', ['apt-get', 'install', '-qy', 'parallel'], work);
  },
  tools: [
    {
      name: 'EveryTest',
      folder: 'everytest',
      edit: { file: 'commands.spec.ts', right: "'100\\n'", wrong: "'101\\n'" },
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
      edit: { file: 'commands.bats', right: '= 100 ]', wrong: '= 101 ]' },
      run: ({ at, report, atOnce, only }) => ({
        command: [join(at, 'node_modules/.bin/bats'), ...(atOnce > 1 ? ['--jobs', String(atOnce)] : []), '--report-formatter', 'junit', '--output', report,
          ...(only ? ['--filter', REPAIRED] : []), 'commands.bats'],
      }),
    },
  ],
};
