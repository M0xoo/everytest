// `expect.any()` and the like in the checks of a plugin, which compares by itself.
import { expect, test } from '../project';

const ROW = "expect(database.table('things'))";
const RIGHT = [
  `${ROW}.toContainRow({ name: expect.any(String), n: expect.any(Number) })`,
  `${ROW}.toContainRow({ name: expect.anything(), n: expect.closeTo(1.501) })`,
  `${ROW}.toContainRow({ name: expect.stringContaining('ad'), about: expect.objectContaining({ tags: expect.arrayContaining(['b']) }) })`,
  `${ROW}.toContainRow({ name: expect.stringMatching(/^a/), about: { tags: expect.arrayOf(String), paid: true } })`,
  `${ROW}.toContainRow({ name: expect.not.stringContaining('x') })`,
  `${ROW}.toHaveRows([expect.objectContaining({ name: 'ada' })])`,
  "expect(database.query('SELECT n FROM things')).toHaveValue(expect.any(Number))",
  "expect(database.query('SELECT about FROM things')).toHaveValue(expect.any(Object))",
  "expect(mail.to()).toContainMessage({ subject: expect.stringContaining('n') })",
];
const WRONG = [
  `${ROW}.toContainRow({ name: expect.any(Number) })`,
  `${ROW}.toContainRow({ n: expect.any(String) })`,
  `${ROW}.toContainRow({ nothing: expect.anything() })`,
  `${ROW}.toContainRow({ n: expect.closeTo(1.52) })`,
  `${ROW}.toContainRow({ name: expect.stringContaining('x') })`,
  `${ROW}.toContainRow({ name: expect.not.stringContaining('ad') })`,
  `${ROW}.toContainRow({ name: expect.stringMatching(/^d/) })`,
  `${ROW}.toContainRow({ about: expect.objectContaining({ tags: ['a'] }) })`,
  `${ROW}.toContainRow({ about: expect.objectContaining({ tags: expect.arrayContaining(['c']) }) })`,
  `${ROW}.toContainRow({ about: { tags: expect.arrayOf(Number), paid: true } })`,
  `${ROW}.toContainRow({ about: { tags: expect.anything() } })`,
  `${ROW}.not.toContainRow({ name: expect.any(String) })`,
  "expect(mail.to()).toContainMessage({ subject: expect.any(Number) })",
];

test('a plugin knows what stands for other values', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test, expect } from 'everytest';
${[...RIGHT, ...WRONG].map((check, i) => `test('${i < RIGHT.length ? 'right' : 'wrong'} ${i}', async ({ database, mail, terminal }) => {
  await database.run('CREATE TABLE things (name text, n real, about text, nothing text)');
  await database.insert('things', { name: 'ada', n: 1.5, about: '{"tags":["a","b"],"paid":true}' });
  await terminal.exec(['sh', '-c', \`printf 'Subject: one\\\\n\\\\nhello\\\\n' | curl -sS "$MAIL" --mail-from a@example.com --mail-rcpt b@example.com --upload-file -\`], { env: { MAIL: await mail.address() } });
  await ${check.replace(/\)$/, ', { timeout: 200 })')};
});
`).join('')}`,
  });
  const { said } = await project.check();
  for (const [i] of RIGHT.entries()) expect(said).toMatch(new RegExp(`✓ .* right ${i} `));
  expect(said).toContain(`${WRONG.length} failed, ${RIGHT.length} passed`);
});
