// What a test looks for can be undefined by mistake. Then a check must not be met by anything that is there.
import { expect, test } from '../project';

const BEGIN = `await database.run('CREATE TABLE things (name text, n int)');
  await database.insert('things', { name: 'ada', n: 1 });`;
const MAIL = `await terminal.exec(['sh', '-c', \`printf 'Subject: one\\\\n\\\\nhello\\\\n' | curl -sS "$MAIL" --mail-from a@example.com --mail-rcpt b@example.com --upload-file -\`], { env: { MAIL: await mail.address() } });`;

/** A check, and what it says. */
const WRONG = {
  "expect(database.table('things')).toContainRow({ name: nobody.name })": 'toContainRow() got undefined as "name"',
  "expect(database.table('things')).not.toContainRow({ name: nobody.name })": 'toContainRow() got undefined as "name"',
  "expect(database.table('things')).toHaveRows([{ n: 1, name: nobody.name }])": 'toHaveRows() got undefined as "[0].name"',
  "expect(database.table('things')).toContainRow({ n: NaN })": 'toContainRow() got NaN as "n"',
  "expect(database.table('things')).toContainRow({ n: expect.any(String) })": 'toContainRow() got ',
  "expect(database.table('things', { name: nobody.name })).toHaveCount(1)": 'table() got undefined as "name"',
  "expect(database.table('things', nobody.name)).toHaveCount(1)": 'table() got undefined,',
  "expect(database.query('SELECT * FROM things WHERE name = ?', nobody.name)).toBeEmpty()": 'query() got undefined,',
  "expect(database.query('SELECT NULL')).toHaveValue(nobody.name)": 'toHaveValue() got undefined,',
  "expect(mail.to()).toContainMessage({ subject: nobody.name })": 'toContainMessage() got undefined as "subject"',
  "expect(mail.to()).toHaveMessages([{ subject: nobody.name }])": 'toHaveMessages() got undefined as "[0].subject"',
  'mail.to().link(nobody.name)': 'link() got undefined,',
  "expect(terminal.getByText('words')).toHaveStyle({ bold: nobody.name })": 'toHaveStyle() got undefined as "bold"',
};

/** What may be undefined, as it says nothing about what is there. */
const RIGHT = [
  "expect(database.table('things')).toHaveCount(1, { timeout: nobody.name })",
  "expect(database.query('SELECT 1 WHERE 1 = 2')).toBeEmpty({ timeout: nobody.name })",
  "expect(database.table('things')).toContainRow({ name: 'ada' }, nobody.name)",
  "expect(terminal.getByText('words', { exact: nobody.name })).toBeVisible()",
];

for (const runtime of ['native', 'node']) {
  test(`what is undefined fits nothing, in ${runtime}`, async ({ project }) => {
    project.env.EVERYTEST_RUNTIME = runtime;
    const begin = (check: string) => [
      check.includes('database') ? BEGIN : '',
      check.includes('mail') ? MAIL : '',
      check.includes('terminal') ? "await terminal.run(['sh', '-c', 'echo words; sleep 5']);" : '',
    ].join('\n  ');
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
const nobody: { name?: any } = {};
${[...Object.keys(WRONG), ...RIGHT].map((check, i) => `test('check ${i}', async ({ database, mail, terminal }) => {\n  ${begin(check)}\n  await ${check};\n});\n`).join('')}`,
    });
    const { said } = await project.check();
    for (const what of Object.values(WRONG)) expect(said).toContain(what);
    expect(said).toContain(`${Object.keys(WRONG).length} failed, ${RIGHT.length} passed`);
  });
}
