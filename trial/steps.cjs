// A reporter for Playwright: what each step of each test took, one test a line, for the comparison with EveryTest's own steps.
const { appendFileSync } = require('node:fs');
module.exports = class {
  onTestEnd(test, result) {
    const steps = [];
    const visit = (step, isInHook) => {
      if (step.category === 'hook' && !isInHook) steps.push({ line: 0, title: step.title, duration: step.duration });
      if (['pw:api', 'expect'].includes(step.category)) return void steps.push({ line: step.location?.line, title: step.title, duration: step.duration, isInHook });
      for (const child of step.steps) visit(child, isInHook || step.category === 'hook');
    };
    for (const step of result.steps) visit(step, false);
    appendFileSync(process.env.STEPS_FILE, `${JSON.stringify({ file: test.location.file, line: test.location.line, duration: result.duration, steps })}\n`);
  }
  printsToStdio() {
    return false;
  }
};
