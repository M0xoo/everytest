// A plugin with pages for Studio: the example passes its checks, and the checks find what Studio could not show.
import { everytest, expect, Project, test } from '../project';
import { spawn } from 'node:child_process';
import { once } from 'node:events';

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

/** `everytest pages` as Studio talks to it. */
async function studio(project: Project) {
  const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env }).filter(([, value]) => value !== null)) as NodeJS.ProcessEnv;
  const pages = spawn(everytest, ['pages'], { cwd: project.directory, env, stdio: ['pipe', 'pipe', 'inherit'] });
  const ended = once(pages, 'exit');
  let said = '';
  pages.stdout.on('data', (data) => (said += data));
  const next = async () => {
    await expect.poll(() => said, { timeout: 20_000 }).toContain('\n');
    const [line] = said.split('\n', 1);
    said = said.slice(line.length + 1);
    return JSON.parse(line);
  };
  let id = 0;
  return {
    first: await next(),
    async ask(action: string, params?: object) {
      pages.stdin.write(JSON.stringify({ id: ++id, plugin: 0, action, params }) + '\n');
      const { id: of, result, error } = await next();
      expect(of).toBe(id);
      return error ?? result;
    },
    async end() {
      pages.stdin.end();
      expect((await ended)[0]).toBe(0);
    },
  };
}

test('Studio gets the pages of a plugin once somebody agreed to it, with its secrets and the project', async ({ project }) => {
  await project.run(create);
  project.edit('tools/tickets.mjs', "return { blocks: [{ block: 'sentence', text: 'No failure has a ticket.', tone: 'quiet' }] };", "return { blocks: [{ block: 'sentence', text: [key, branch].join() }] };");
  project.edit('tools/tickets.mjs', 'show({ file })', 'show({ file, key, branch })');
  project.edit('tools/tickets.mjs', 'done: new Map() }', 'done: new Map(), key: options.key, branch }');
  project.edit('tools/tickets.mjs', 'params: { options, directory } }', 'params: { options, directory, branch } }');
  project.edit('tools/tickets.mjs', 'options: [', "options: [{ name: 'key', description: 'A key' },");
  project.write({ 'everytest.config.ts': `export default { studio: [{ plugin: '${TICKETS}', file: 'tickets.json', key: { secret: 'TICKETS_KEY' } }] };\n` });
  await project.run(['git', 'init', '-q', '-b', 'gifts']);
  project.env.TICKETS_KEY = 'of-the-team';
  project.env.XDG_CONFIG_HOME = project.at('settings');
  let pages = await studio(project);
  expect(pages.first).toEqual({ plugins: [TICKETS] });
  expect(await pages.ask('page', { page: 'tickets' })).toMatchObject({ code: 'closed' });
  expect(await pages.ask('start')).toEqual({ asks: expect.stringContaining(`names a program of its own:\n\n    ${TICKETS}`) });
  const all = { pages: { pages: [{ id: 'tickets', name: 'Tickets' }] } };
  expect(await pages.ask('agree')).toEqual(all);
  expect(await pages.ask('page', { page: 'tickets' })).toEqual({ blocks: [{ block: 'sentence', text: 'of-the-team,gifts' }] });
  expect(await pages.ask('page', { page: 'fly' })).toEqual({ code: 'invalid', message: 'there is no page fly' });
  await pages.end();
  pages = await studio(project);
  expect(await pages.ask('start')).toEqual(all);
  // A yes can be taken back, and given again.
  expect(await pages.ask('refuse')).toEqual({ asks: expect.stringContaining(TICKETS) });
  expect(await pages.ask('page', { page: 'tickets' })).toMatchObject({ code: 'closed' });
  await pages.end();
  pages = await studio(project);
  expect(await pages.ask('start')).toEqual({ asks: expect.stringContaining(TICKETS) });
  expect(await pages.ask('agree')).toEqual(all);
  await pages.end();
  // Another version of it is another program.
  project.edit('tools/tickets.mjs', "name: 'Tickets'", "name: 'Cards'");
  pages = await studio(project);
  expect(await pages.ask('start')).toEqual({ asks: expect.stringContaining('which is not the version in the lock file') });
  await pages.end();
});

test('Studio hears why a plugin has no pages', async ({ project }) => {
  await project.run(create);
  project.agree(TICKETS);
  project.write({ 'everytest.config.ts': `export default { studio: '${TICKETS}' };\n` });
  let pages = await studio(project);
  expect(await pages.ask('start')).toMatchObject({ code: 'invalid', message: expect.stringContaining('the option `file` is missing') });
  await pages.end();
  project.write({ 'everytest.config.ts': 'export default { studio: 7 };\n' });
  pages = await studio(project);
  expect(pages.first).toEqual({ plugins: [], problem: expect.stringContaining('`studio` in the config is a plugin') });
  await pages.end();
});
