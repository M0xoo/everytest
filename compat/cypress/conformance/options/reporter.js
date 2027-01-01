// A reporter of the project's own, as Mocha has them. It writes down all that it is told.
const { appendFileSync } = require('node:fs');

const EVENTS = ['start', 'end', 'suite', 'suite end', 'test', 'test end', 'pass', 'fail', 'pending', 'retry', 'hook', 'hook end', 'waiting', 'ready', 'run end'];
const call = (one, name) => (typeof one[name] === 'function' ? one[name]() : `no ${name}`);
const about = (one) => {
  if (!one || typeof one !== 'object') return one;
  if (one instanceof Error || (one.message !== undefined && !one.title)) return { error: one.name, isError: one instanceof Error, message: one.message, hasStack: typeof one.stack, actual: one.actual, expected: one.expected, showDiff: one.showDiff };
  const { title, type, root, state, duration, speed, pending, sync, async: waits, timedOut, file, parent, suites, tests, body, err, invocationDetails, hookName, failedFromHookId, final } = one;
  return {
    kind: one.constructor?.name, title, type, root, state, duration: typeof duration, speed: typeof speed, pending, sync, waits, timedOut, file, parent: parent?.title, body: typeof body, err: err && about(err), invocationDetails: typeof invocationDetails, hookName, failedFromHookId, final,
    fullTitle: call(one, 'fullTitle'), titlePath: call(one, 'titlePath'), isPending: call(one, 'isPending'), slow: call(one, 'slow'), retries: call(one, 'retries'), currentRetry: call(one, 'currentRetry'),
    suites: suites?.map((suite) => suite.title), tests: tests?.map((test) => [test.title, test.state ?? null]), context: one._testConfig,
  };
};

module.exports = class Told {
  constructor(runner, options) {
    const facts = [];
    const write = (title) => appendFileSync(process.env.FACTS, `${JSON.stringify({ title: `a reporter ${title}`, attempt: 0, facts: facts.splice(0) })}\n`);
    const { reporterOptions, reporterOption, reporter } = options ?? {};
    facts.push(['given', [runner.constructor?.name, runner.total ?? null, typeof runner.stats, about(runner.suite), { reporterOptions, reporterOption, reporter }, Object.keys(options ?? {}).sort()]]);
    write('is made');
    for (const event of EVENTS) {
      runner.on(event, (one, more) => {
        facts.push([event, [about(one), about(more)]]);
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
