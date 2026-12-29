import type { FullConfig, FullResult, Reporter, Suite, TestCase, TestResult, TestStep } from '@playwright/test/reporter';

/** Says what a reporter of a project gets to know. */
export default class Told implements Reporter {
  private lines: string[] = [];

  constructor(private options: { mark?: string }) {}

  onBegin(config: FullConfig, suite: Suite) {
    this.lines.push(`begin ${config.projects.map((project) => project.name)} ${suite.allTests().length}`);
  }

  onStepEnd(test: TestCase, result: TestResult, step: TestStep) {
    if (step.category === 'test.step') this.lines.push(`step ${test.title} #${result.retry} ${step.titlePath().join(' > ')} ${!!step.error}`);
  }

  onStdOut(chunk: string | Buffer, test?: TestCase) {
    this.lines.push(`out ${test?.title} ${chunk.toString().trim()}`);
  }

  onTestEnd(test: TestCase, result: TestResult) {
    const attached = result.attachments.filter(({ name }) => name !== 'error-context');
    const known = attached.map(({ name, contentType, body }) => `${name} ${contentType} ${body}`);
    this.lines.push(`end ${test.titlePath().join(' > ')} #${result.retry} ${result.status} ${test.expectedStatus} ${test.outcome()} ${test.tags} ${known}`);
  }

  onEnd(result: FullResult) {
    this.lines.push(`over ${result.status}`);
    for (const line of this.lines.sort()) console.log(`told${this.options.mark ?? ''}: ${line}`);
  }
}
