// The order that the front page follows: its test runs, and sees when the shop leaves something out.
import { join } from 'node:path';
import { expect, test, type Project } from '../project';
import { ROOT } from './docs';

const LEFT_OUT = [
  ['the row', "('Ada', 36)", "('Ada', 35)", 'database.table'],
  ['the message', "state: 'placed'", "state: 'lost'", 'kafka.topic'],
  ['the mail', 'subject: `Your order', 'subject: `An order', 'mail.to'],
];

const shop = async (project: Project) => {
  project.copy(join(ROOT, 'examples/order'));
  expect((await project.run(['npm', 'ci', '--ignore-scripts', '--no-audit', '--no-fund'])).exitCode).toBe(0);
};

test('the order of the front page', async ({ project }) => {
  await shop(project);
  const { said, exitCode } = await project.check();
  expect(said).toMatch(/^ {2}1 passed/m);
  expect(exitCode).toBe(0);
});

for (const [what, from, to, named] of LEFT_OUT) {
  test(`the order of the front page, with ${what} wrong`, async ({ project }) => {
    await shop(project);
    project.edit('server.mjs', from, to);
    const line = 1 + project.read('order.spec.ts').split('\n').findIndex((text) => text.includes(named));
    const { said, exitCode } = await project.check();
    expect(said).toContain(`at order.spec.ts:${line}:`);
    expect(said).toMatch(/^ {2}1 failed/m);
    expect(exitCode).toBe(1);
  });
}
