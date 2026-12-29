import { test, expect } from 'everytest';

test('goes on when told', async ({ terminal }) => {
  await terminal.run(`sh -c 'echo Waiting; until [ -f go ]; do sleep 0.05; done; echo Gone'`);
  await expect(terminal.getByText('Waiting')).toBeVisible();
  await expect(terminal.getByText('Gone')).toBeVisible({ timeout: 20_000 });
});

test('asks for a name', async ({ terminal }) => {
  await terminal.run(`sh -c 'echo "I am $$. Name?"; read name; echo "Hello $name"; sleep 60'`);
  await expect(terminal.getByText('Name?')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hallo Ada')).toBeVisible();
  await expect(terminal.getByText('Goodbye')).toBeVisible();
});

test('says two things', async ({ terminal }) => {
  await terminal.run(`sh -c 'echo Name?; stty -echo; read name; clear; echo "Hello $name"; sleep 0.2'`);
  await expect(terminal.getByText('Name?')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
});
