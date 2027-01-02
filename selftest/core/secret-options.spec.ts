// A secret option goes to the plugin and nowhere else.
import { everytest, expect, Project, test } from '../project';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const VALUE = 'correct-horse-battery';
const TEST = `import { expect, test } from 'everytest';
test('reads', async ({ notes }) => {
  await notes.write('a.txt', 'x');
  console.log('got', await notes.read('secret.txt'));
  expect(await notes.read('secret.txt')).toBe('other');
});
`;

async function set(project: Project, secrets = '') {
  await project.run([everytest, 'plugin', 'new', 'fixture', 'tools/notes.mjs']);
  await project.run([everytest, 'plugin', 'new', 'secrets', 'tools/vault.mjs']);
  project.edit('tools/notes.mjs', "options: [{", "options: [{ name: 'password', description: 'What to say' }, {");
  project.edit('tools/notes.mjs', 'return { folder };', "writeFileSync(join(folder, 'secret.txt'), String(options.password));\n  return { folder };");
  project.write({
    'a.spec.ts': TEST,
    'secrets.json': JSON.stringify({ NOTES_PASSWORD: VALUE }),
    'everytest.config.ts': `export default { plugins: { notes: './tools/notes.mjs' }, ${secrets}
      reporter: [['list'], ['json', { outputFile: 'out.json' }]], use: { notesOptions: { password: { secret: 'NOTES_PASSWORD' } } } };\n`,
  });
  const programs = Object.fromEntries(['./tools/notes.mjs', './tools/vault.mjs'].map((name) => {
    return [name, { sha256: createHash('sha256').update(readFileSync(project.at(name))).digest('hex') }];
  }));
  project.write({ 'everytest.lock': JSON.stringify({ programs }) });
  project.env.CI = '1';
}

test('a new plugin for secrets passes its checks', async ({ project }) => {
  await set(project);
  const checked = await project.run([everytest, 'plugin', 'check', './tools/vault.mjs']);
  expect(checked.stdout).not.toContain('✗');
  expect(checked.stdout.match(/✓/g)).toHaveLength(6);
  expect(checked.stdout).toContain('! Not seen: whether it knows any');
  expect(checked.exitCode).toBe(0);
  const known = await project.run([everytest, 'plugin', 'check', './tools/vault.mjs', '--', 'NOTES_PASSWORD']);
  expect(known.stdout).toContain(`✓ knows NOTES_PASSWORD (${VALUE.length} characters)`);
  expect(known.stdout).not.toContain(VALUE);
  expect(known.exitCode).toBe(0);
  const other = await project.run([everytest, 'plugin', 'check', './tools/vault.mjs', '--', 'OTHER']);
  expect(other.stdout).toContain('✗ knows OTHER: `get` failed: there is no OTHER');
  expect(other.exitCode).toBe(1);
});

for (const [from, secrets, variable] of [
  ['the environment', '', VALUE],
  ['a plugin', "secrets: './tools/vault.mjs',", 'not-this-one'],
]) {
  test(`a secret from ${from} arrives, and nobody else sees it`, async ({ project }) => {
    await set(project, secrets);
    project.env.NOTES_PASSWORD = variable;
    const { said, exitCode } = await project.check();
    expect(project.read('files/secret.txt')).toBe(VALUE);
    expect(said).toContain('got •••');
    expect(said).not.toContain(VALUE);
    expect(project.read('out.json')).not.toContain(VALUE);
    expect(exitCode).toBe(1);
  });
}

test('one that is not there fails the test and says so', async ({ project }) => {
  await set(project);
  project.env.NOTES_PASSWORD = null;
  expect((await project.check()).said).toContain('there is no secret "NOTES_PASSWORD": it is no variable of the environment');
  await set(project, "secrets: './tools/vault.mjs',");
  project.write({ 'secrets.json': '{}' });
  expect((await project.check()).said).toContain('cannot get the secret "NOTES_PASSWORD": there is no NOTES_PASSWORD');
});

test('one that a plugin makes itself is hidden from then on', async ({ project }) => {
  await project.run([everytest, 'plugin', 'new', 'fixture', 'tools/notes.mjs']);
  project.edit('tools/notes.mjs', "return { folder };", `send({ event: 'secret', data: '${VALUE}' });\n  writeFileSync(join(folder, 'secret.txt'), '${VALUE}');\n  return { folder };`);
  project.write({ 'a.spec.ts': TEST, 'everytest.config.ts': "export default { plugins: { notes: './tools/notes.mjs' } };\n" });
  const sha256 = createHash('sha256').update(readFileSync(project.at('tools/notes.mjs'))).digest('hex');
  project.write({ 'everytest.lock': JSON.stringify({ programs: { './tools/notes.mjs': { sha256 } } }) });
  project.env.CI = '1';
  const { said } = await project.check();
  expect(said).toContain('got •••');
  expect(said).not.toContain(VALUE);
});
