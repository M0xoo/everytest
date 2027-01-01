// A reporter of the project's own, as Mocha has them. It writes down all that it is told.
const { appendFileSync } = require('node:fs');

const EVENTS = ['start', 'end', 'suite', 'suite end', 'test', 'test end', 'pass', 'fail', 'pending', 'retry', 'hook', 'hook end', 'waiting', 'ready', 'run end'];
const call = (one, name) => (typeof one[name] === 'function' ? one[name]() : `no ${name}`);
const about = (one) => {
  if (!one) return one;
  if (one.title === undefined) return { error: one.name, message: one.message, hasStack: typeof one.stack, actual: one.actual, expected: one.expected, showDiff: one.showDiff };
  const { title, type, root, pending, file, parent, suites, tests, hookName } = one;
  const shown = { title, type, parent: parent?.title, fullTitle: call(one, 'fullTitle') };
  // What a hook says of its state is that of the test.
  if (hookName && type === 'hook') return shown;
  if (suites) return { ...shown, root, file, titlePath: one.titlePath(), suites: suites.map((suite) => suite.title), tests: tests.map((test) => [test.title, test.state]), total: call(one, 'total') };
  return { ...shown, pending, state: one.state, err: about(one.err), body: typeof one.body, isPending: call(one, 'isPending'), titlePath: call(one, 'titlePath') };
};

module.exports = class Told {
  constructor(runner, options) {
    const facts = [];
    const write = (title) => appendFileSync(process.env.FACTS, `${JSON.stringify({ title: `a reporter ${title}`, attempt: 0, facts: facts.splice(0) })}\n`);
    const { reporterOptions, reporterOption, reporter } = options ?? {};
    facts.push(['given', [runner.total ?? null, process.cwd().split(/[\\/]/).at(-1), typeof runner.stats, about(runner.suite), { reporterOptions, reporterOption, reporter }, Object.keys(options ?? {}).sort()]]);
    write('is made');
    for (const event of EVENTS) {
      runner.on(event, (one, more) => {
        // What is tried again is told without the suite it is in.
        facts.push([event, event === 'retry' ? [one.title, about(more ?? one.err)] : [about(one), about(more)]]);
        if (event === 'pass' || event === 'test end') facts.push(['took', [typeof one.duration, call(one, 'currentRetry')]]);
        if (event === 'end') {
          const { duration, start, end, ...stats } = runner.stats ?? {};
          facts.push(['stats', [stats, typeof duration, typeof start, typeof end]]);
          write('hears');
        }
      });
    }
    this.done = (failures, exit) => {
      facts.push(['done', [failures, typeof exit]]);
      write('is done');
      exit?.(failures);
    };
  }
};
