import { DatabaseSync } from 'node:sqlite';
import { join } from 'node:path';

const REPAIRED = 'adds up what a customer spent';

export default {
  platform: 'database',
  name: 'SQLite',
  tests: [
    'begins with what the schema puts there', 'adds an order', 'adds up what a customer spent', 'changes a customer',
    'deletes the orders with their customer', 'refuses a second customer with the same name', 'refuses an order for nobody', 'refuses an order for nothing',
  ],
  repaired: REPAIRED,
  // The tests work in memory, where nobody else can look. In the round that does not count they use files.
  isSeenOnlyInFiles: true,
  /** What is in the database of each test when it ends. */
  effect: (lines, files) => files.filter((file) => file.endsWith('.db')).map((file) => {
    const database = new DatabaseSync(file, { readOnly: true });
    const rows = ['customers', 'orders'].map((table) => database.prepare(`SELECT * FROM ${table} ORDER BY id`).all());
    database.close();
    return JSON.stringify(rows);
  }),
  tools: [
    {
      name: 'EveryTest',
      folder: 'everytest',
      edit: { file: 'orders.spec.ts', right: 'toHaveValue(20)', wrong: 'toHaveValue(21)' },
      run: ({ everytest, report, atOnce, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Vitest',
      version: '5.1.2',
      how: "Node's own SQLite in memory, one process, one test after another",
      folder: 'vitest',
      edit: { file: 'orders.test.ts', right: 'toBe(20)', wrong: 'toBe(21)' },
      run: ({ at, report, atOnce, only }) => ({
        command: [join(at, 'node_modules/.bin/vitest'), 'run', '--reporter=default', '--reporter=junit', `--outputFile.junit=${join(report, 'report.xml')}`,
          `--maxWorkers=${atOnce}`, ...(only ? ['-t', REPAIRED] : [])],
      }),
    },
  ],
};
