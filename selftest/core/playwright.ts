// Reads the reports that both Playwright and EveryTest write. What is expected of them was recorded from Playwright:
//   RECORD_WITH=<folder with @playwright/test>/node_modules everytest check options reporters -u all
import { symlinkSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, Project } from '../project';

const recordWith = process.env.RECORD_WITH;

/** Runs the tests of a project, with Playwright when its answers are recorded. */
export function run(project: Project, given: string[], env: Record<string, string>) {
  if (!recordWith) return project.run([everytest, 'check', '--no-session', ...given], env);
  if (!project.has('node_modules')) symlinkSync(recordWith, project.at('node_modules'));
  return project.run([join(recordWith, '.bin/playwright'), 'test', ...given], env);
}
