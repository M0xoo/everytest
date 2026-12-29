// Reads the JSON report of Playwright, which EveryTest writes too.
const VERDICTS = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' };
export const plain = (text) => text.replace(/\u001b\[[\d;]*m/g, '');
export const lines = (message = '') => plain(message).split('\n').map((line) => line.trim()).filter(Boolean).slice(0, 6).join(' | ').slice(0, 600);

/** How many tests ran at the same time: the most that did so for a twentieth of the run or longer. */
function together(results) {
  const changes = results.flatMap(({ startTime, duration }) => [[Date.parse(startTime), 1], [Date.parse(startTime) + duration, -1]]).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const whole = changes.length ? changes.at(-1)[0] - changes[0][0] : 0;
  const spent = [];
  let running = 0;
  changes.forEach(([time, change], at) => {
    running += change;
    spent[running] = (spent[running] ?? 0) + (changes[at + 1]?.[0] ?? time) - time;
  });
  let longer = 0;
  for (let count = spent.length - 1; count > 0; count--) {
    longer += spent[count] ?? 0;
    if (longer >= whole / 20) return count;
  }
  return 0;
}

/** The tests of a JSON report by their names. Tests of the same name are told apart by their order. */
export function read(report) {
  const tests = new Map();
  const ran = [];
  const visit = (suite, titles) => {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests) {
        const title = [test.projectName, spec.file, ...titles, spec.title].join(' › ');
        let name = title;
        for (let again = 2; tests.has(name); again++) name = `${title} (${again})`;
        const last = test.results.at(-1);
        ran.push(...test.results.filter(({ status }) => status !== 'skipped'));
        const verdict = test.status === 'skipped' && test.results.some(({ status }) => status === 'interrupted') ? 'interrupted' : VERDICTS[test.status];
        const error = last?.error?.message ?? last?.errors?.[0]?.message;
        const duration = test.results.reduce((sum, result) => sum + result.duration, 0);
        const start = Date.parse(test.results[0]?.startTime);
        tests.set(name, { verdict, error: lines(error), start, duration, file: spec.file, line: spec.line, project: test.projectName });
      }
    }
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  for (const file of report.suites ?? []) visit(file, []);
  tests.together = together(ran);
  tests.root = report.config?.rootDir;
  tests.maxFailures = report.config?.maxFailures ?? 0;
  tests.dependencies = (report.config?.projects ?? []).flatMap(({ dependencies = [], teardown }) => [...dependencies, teardown ?? []].flat());
  tests.errors = (report.errors ?? []).map(({ message }) => lines(message));
  return tests;
}
