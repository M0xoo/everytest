// A plugin with pages for Studio: the example passes its checks, and the checks find what Studio could not show.
import { everytest, expect, test } from '../project';

const TICKETS = './tools/tickets.mjs';
const create = [everytest, 'plugin', 'new', 'studio', 'tools/tickets.mjs'];
const check = [everytest, 'plugin', 'check', TICKETS, 'file=tickets.json'];

test('a new plugin for Studio passes its checks, and does once what is pressed twice', async ({ project }) => {
  const made = await project.run(create);
  expect(made.stdout).toContain(`studio: [{ plugin: '${TICKETS}', file: 'tickets.json' }]`);
  const checked = await project.run(check);
  expect(checked.said).not.toContain('✗');
  expect(checked.stdout).toContain('✓ has pages that Studio can show (Tickets)');
  expect(checked.stdout).toContain('! Not pressed: its buttons');
  expect(checked.exitCode).toBe(0);
  const pressed = await project.run([...check, '--', 'make']);
  expect(pressed.stdout).toContain('✓ does "make" once when the same press comes twice (T-1 is made)');
  expect(pressed.exitCode).toBe(0);
  expect(JSON.parse(project.read('tickets.json'))).toHaveLength(1);
});

for (const [what, from, to, says] of [
  ['takes any page', "throw failure('invalid', `there is no page ${page}`)", 'return { blocks: [] }', '✗ refuses a page it does not have: "fly" was answered as if it were there'],
  ['takes any button', "throw failure('invalid', `there is no button ${action}`)", 'return {}', '✗ refuses a button it does not have: "fly" was answered as if it were there'],
  ['leads to a file', 'end: id }', "end: id, open: { to: 'url', url: 'file:///etc/hosts' } }", 'leads to file:///etc/hosts, and Studio only opens http:// and https://'],
  ['shows what Studio does not know', "block: 'list', rows", "block: 'table', rows", 'block 1 is of a kind that Studio does not know'],
  ['does a press again', 'if (!project.done.has(press)) ', '', '✗ does "make" once when the same press comes twice: the first answer was'],
  ['forgets its other projects', 'projects.delete(session)', 'projects.clear()', '✗ goes on when another project is closed'],
]) {
  test(`plugin check finds a plugin for Studio that ${what}`, async ({ project }) => {
    await project.run(create);
    project.edit('tools/tickets.mjs', from, to);
    project.write({ 'tickets.json': JSON.stringify([{ id: 'T-0', test: 'a', error: 'b' }]) });
    const { said, exitCode } = await project.run([...check, '--', 'make']);
    expect(said).toContain(says);
    expect(exitCode).toBe(1);
  });
}
