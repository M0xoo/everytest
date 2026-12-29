// A reporter for both tools: when each step of a test began and how long it took.
import { writeFileSync } from 'node:fs';
export default class Steps {
  tests = [];
  printsToStdio() { return false; }
  onTestEnd(test, result) {
    const seen = (step, depth) => [
      { title: step.title, category: step.category, depth, start: step.startTime.getTime(), duration: step.duration, line: step.location?.line, file: step.location?.file.split('/').slice(-3).join('/') },
      ...step.steps.flatMap((child) => seen(child, depth + 1)),
    ];
    this.tests.push({ title: test.titlePath().join(' › '), line: test.location.line, status: result.status, start: result.startTime.getTime(), duration: result.duration, steps: result.steps.flatMap((step) => seen(step, 0)) });
  }
  onEnd() { if (process.env.STEPS_FILE) writeFileSync(process.env.STEPS_FILE, JSON.stringify(this.tests)); }
}
