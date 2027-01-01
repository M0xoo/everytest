// Reads the JSON report of Playwright, which EveryTest writes too.
const VERDICTS = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' };
export const plain = (text) => text.replace(/\u001b\[[\d;]*m/g, '');
export const lines = (message = '') => plain(message).split('\n').map((line) => line.trim()).filter(Boolean).slice(0, 6).join(' | ').slice(0, 600);

/** The tests of a JSON report by their names. Tests of the same name are told apart by their order. */
export function read(report) {
  const tests = new Map();
  const visit = (suite, titles) => {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests) {
        const title = [test.projectName, spec.file, ...titles, spec.title].join(' › ');
        let name = title;
        for (let again = 2; tests.has(name); again++) name = `${title} (${again})`;
        const last = test.results.at(-1);
        const verdict = test.status === 'skipped' && test.results.some(({ status }) => status === 'interrupted') ? 'interrupted' : VERDICTS[test.status];
        const error = last?.error?.message ?? last?.errors?.[0]?.message;
        const duration = test.results.reduce((sum, result) => sum + result.duration, 0);
        tests.set(name, { verdict, error: lines(error), duration, file: spec.file, line: spec.line, project: test.projectName });
      }
    }
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  for (const file of report.suites ?? []) visit(file, []);
  tests.root = report.config?.rootDir;
  tests.dependencies = (report.config?.projects ?? []).flatMap(({ dependencies = [], teardown }) => [...dependencies, teardown ?? []].flat());
  tests.errors = (report.errors ?? []).map(({ message }) => lines(message));
  return tests;
}
