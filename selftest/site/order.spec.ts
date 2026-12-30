// The order that the front page follows: its test runs, and sees when the shop leaves something out.
import { join } from 'node:path';
import { expect, test } from '../project';
import { ROOT } from './docs';

const LEFT_OUT = [
  ['the row', "('Ada', 36)", "('Ada', 35)", 'toContainRow'],
  ['the message', "state: 'placed'", "state: 'lost'", "kafka.topic('orders')"],
  ['the mail', 'subject: `Your order', 'subject: `An order', "mail.to('ada@example.com')"],
];

test('the order of the front page', async ({ project }) => {
  project.copy(join(ROOT, 'examples/order'));
  const { said, exitCode } = await project.check();
  expect(said).toMatch(/^ {2}1 passed/m);
  expect(exitCode).toBe(0);
});

for (const [what, from, to, named] of LEFT_OUT) {
  test(`the order of the front page, with ${what} wrong`, async ({ project }) => {
    project.copy(join(ROOT, 'examples/order'));
    project.edit('server.mjs', from, to);
    const { said, exitCode } = await project.check();
    expect(said).toContain(named);
    expect(said).toMatch(/^ {2}1 failed/m);
    expect(exitCode).toBe(1);
  });
}
