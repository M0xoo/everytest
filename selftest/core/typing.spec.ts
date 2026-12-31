// What is typed into an ordinary field helps to understand a failure, and a password is nobody's business.
import { expect, test } from '../project';

const PAGE = `<label>Customer <input disabled></label><label>Password <input type="password" disabled></label>
  <label>Slow <input oninput="for (;;);"></label><label>Slow password <input type="password" oninput="for (;;);"></label>`;
const spec = (step: string) => `import { test } from 'everytest';
const given = process.env.GIVEN!;
test('types', async ({ page }) => {
  test.setTimeout(3000);
  await page.setContent(${JSON.stringify(PAGE)});
  ${step}
});
`;
// More than a terminal keeps for a program that does not read it.
const typed = (before: string) => `import { expect, test } from 'everytest';
test('types', async ({ terminal }) => {
  test.setTimeout(3000);
  await terminal.run("${before}; echo ready; sleep 60");
  await expect(terminal.getByText('ready')).toBeVisible();
  await terminal.type(process.env.GIVEN! + '\\n'.repeat(200_000));
});
`;
const given = ['kept', 'quiet', '4711'].join('-');

for (const runtime of [null, 'node']) {
  const by = runtime ?? 'Rust';

  for (const [what, step] of [
    ['a field that is not ready', "getByLabel('Customer').fill(given, { timeout: 1000 })"],
    ['a field that never gets ready', "getByLabel('Customer').fill(given)"],
    ['a field whose page hangs', "getByLabel('Slow', { exact: true }).fill(given)"],
  ]) {
    test(`shows what goes into ${what}, by ${by}`, async ({ project }) => {
      project.write({ 'a.spec.ts': spec(`await page.${step};`) });
      Object.assign(project.env, { GIVEN: given, EVERYTEST_RUNTIME: runtime });
      const { said, exitCode } = await project.check();
      expect(exitCode).toBe(1);
      expect(said).toContain(`.fill('${given}')`);
      expect(project.read('.everytest/last-run.json')).toContain(`.fill('${given}')`);
    });
  }

  for (const [what, step] of [
    ['a password field that is not ready', "getByLabel('Password', { exact: true }).fill(given, { timeout: 1000 })"],
    ['a password field that never gets ready', "getByLabel('Password', { exact: true }).fill(given)"],
    ['a password field whose page hangs', "getByLabel('Slow password').fill(given)"],
  ]) {
    test(`hides what goes into ${what}, by ${by}`, async ({ project }) => {
      project.write({ 'a.spec.ts': spec(`await page.${step};`) });
      Object.assign(project.env, { GIVEN: given, EVERYTEST_RUNTIME: runtime });
      const { said, exitCode } = await project.check();
      expect(exitCode).toBe(1);
      for (const text of [said, project.read('.everytest/last-run.json')]) {
        expect(text).toContain(".fill('•••')");
        expect(text).not.toContain(given);
        expect(text).not.toContain('the field was not found');
      }
    });
  }

  test(`hides what goes into no field at all, and says why, by ${by}`, async ({ project }) => {
    project.write({ 'a.spec.ts': spec("await page.getByLabel('Name').fill(given, { timeout: 1000 });") });
    Object.assign(project.env, { GIVEN: given, EVERYTEST_RUNTIME: runtime });
    const { said } = await project.check();
    expect(said).toContain(".fill('•••') (hidden: the field was not found)");
    expect(said + project.read('.everytest/last-run.json')).not.toContain(given);
  });
}

for (const [what, before, isShown] of [['shows', 'true', true], ['hides, where a password goes,', 'stty -echo', false]] as const) {
  test(`${what} what a program in a terminal does not read`, async ({ project }) => {
    test.skip(process.platform === 'win32', 'Windows does not say whether a program shows what is typed');
    project.write({ 'a.spec.ts': typed(before) });
    project.env.GIVEN = given;
    const { said, exitCode } = await project.check();
    expect(exitCode).toBe(1);
    expect(said).toContain('.type(');
    const [steps] = said.split('The terminal then');
    if (isShown) expect(steps).toContain(given);
    else expect(said).not.toContain(given);
  });
}
