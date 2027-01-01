// Talks to `everytest recorder` as Studio does: steps on its stdin, and on its stdout what came of them.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { everytest, expect, Project, test } from '../project';

const PAGE = `data:text/html,${encodeURIComponent(`<h1>Tins</h1><button onclick="this.textContent = 'In the cart'">Add</button>
  <label>Password <input type="password"></label>`)}`;

async function recorder(project: Project) {
  const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env }).filter(([, value]) => value !== null)) as NodeJS.ProcessEnv;
  const program = spawn(everytest, ['recorder'], { cwd: project.directory, env, stdio: ['pipe', 'pipe', 'inherit'] });
  const ended = once(program, 'exit');
  let said = '';
  program.stdout.on('data', (data) => (said += data));
  return {
    async does(code: string, starts_over = false, in_terminal = false) {
      said = '';
      program.stdin.write(JSON.stringify({ code, starts_over, in_terminal }) + '\n');
      await expect.poll(() => said, { timeout: 20_000 }).toContain('"event":"finished"');
      const events = said.trim().split('\n').map((line) => JSON.parse(line));
      const of = (name: string) => events.filter(({ event }) => event === name);
      return {
        error: of('step_ended').at(-1)?.error,
        lines: of('seen').at(-1)?.view.lines.map((line: string) => line.trim()),
        areas: of('seen').at(-1)?.view.areas,
        pictures: of('screen').length,
      };
    },
    // What the program in the terminal prints by itself comes without being asked for.
    shows: (text: string) => expect.poll(() => said, { timeout: 20_000 }).toContain(text),
    async end() {
      program.stdin.end();
      expect((await ended)[0]).toBe(0);
    },
  };
}

test('each step that is recorded is done in the page that the last one left', async ({ project }) => {
  project.write({ 'everytest.config.ts': 'export default {};' });
  const page = await recorder(project);
  const opened = await page.does(`await page.goto(${JSON.stringify(PAGE)});`);
  expect(opened.lines).toEqual(['heading "Tins"', 'button "Add"', 'textbox "Password"']);
  expect(opened.areas).toHaveLength(3);
  expect(opened.pictures).toBeGreaterThan(0);
  const pressed = await page.does(`await page.getByRole('button', { name: 'Add' }).click();`);
  expect(pressed.error).toBe(null);
  expect(pressed.lines).toContain('button "In the cart"');
  const refused = await page.does(`await page.getByRole('heading').fill('a');`);
  expect(refused.error).toContain('is not an input');
  expect(refused.lines).toContain('button "In the cart"');
  const typed = await page.does(`await page.getByLabel('Password').fill(String(Math.random()));`);
  expect(typed.lines).toContain('textbox "Password" [value "•••"]');
  const again = await page.does(`await page.goto(${JSON.stringify(PAGE)});`, true);
  expect(again.lines).toContain('button "Add"');
  await page.end();
});

test('steps in a terminal are recorded, and what the program prints later is told', async ({ project }) => {
  project.write({
    'everytest.config.ts': 'export default {};',
    'greet.js': `process.stdout.write('Your name? ');
      process.stdin.once('data', (name) => setTimeout(() => { console.log('Hello ' + name); process.exit(); }, 700));`,
  });
  const terminal = await recorder(project);
  expect((await terminal.does(`await terminal.run('node greet.js');`, false, true)).error).toBe(null);
  await terminal.shows('Your name?');
  expect((await terminal.does(`await terminal.type('A');`, false, true)).error).toBe(null);
  expect((await terminal.does(`await terminal.submit('da');`, false, true)).error).toBe(null);
  await terminal.shows('Hello Ada');
  const checked = await terminal.does(`await expect(terminal).toHaveExitCode(0);`, false, true);
  expect(checked.error).toBe(null);
  await terminal.does(`await terminal.run('node greet.js');`, true, true);
  await terminal.shows('Your name?');
  await terminal.end();
});
