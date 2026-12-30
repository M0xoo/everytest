import { expect, test } from 'everytest';

const program = (name: string) => ['bash', `${process.env.PROGRAMS}/${name}.sh`];

test('answers a question', async ({ terminal }) => {
  await terminal.run(program('ask'));
  await expect(terminal.getByText('Name?')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});

test('types a password that is not shown', async ({ terminal }) => {
  await terminal.run(program('secret'));
  await expect(terminal.getByText('Password:')).toBeVisible();
  await terminal.submit('hunter2');
  await expect(terminal.getByText('7 characters')).toBeVisible();
  await expect(terminal.getByText('hunter2')).toBeHidden();
});

test('chooses from a menu', async ({ terminal }) => {
  await terminal.run(program('menu'));
  await expect(terminal.getByText('> Apple')).toBeVisible();
  await terminal.press('ArrowDown');
  await terminal.press('ArrowDown');
  await expect(terminal.getByText('> Cherry')).toHaveStyle({ inverse: true });
  await terminal.press('Enter');
  await expect(terminal.getByText('You chose Cherry')).toBeVisible();
});

test('goes back up in a menu', async ({ terminal }) => {
  await terminal.run(program('menu'));
  await expect(terminal.getByText('> Apple')).toBeVisible();
  await terminal.press('ArrowDown');
  await expect(terminal.getByText('> Banana')).toBeVisible();
  await terminal.press('ArrowUp');
  await expect(terminal.getByText('> Apple')).toBeVisible();
  await terminal.press('Enter');
  await expect(terminal.getByText('You chose Apple')).toBeVisible();
});

test('shows a failure in red', async ({ terminal }) => {
  await terminal.run(program('build'));
  await expect(terminal.getByText('compiled')).toHaveStyle({ color: 'green' });
  await expect(terminal.getByText('failed')).toHaveStyle({ color: 'red' });
});

test('says its exit code', async ({ terminal }) => {
  await terminal.run(program('build'));
  await expect(terminal).toHaveExitCode(3);
});

test('follows the size of the window', async ({ terminal }) => {
  await terminal.run(program('size'), { columns: 80, rows: 24 });
  await expect(terminal.getByText('now 80 columns')).toBeVisible();
  await terminal.resize({ columns: 100, rows: 24 });
  await expect(terminal.getByText('now 100 columns')).toBeVisible();
});

test('stops with control c', async ({ terminal }) => {
  await terminal.run(program('serve'));
  await expect(terminal.getByText('serving')).toBeVisible();
  await terminal.press('Control+c');
  await expect(terminal.getByText('stopped')).toBeVisible();
  await expect(terminal).toHaveExitCode(130);
});
