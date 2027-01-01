// What a person or an agent reads after a run: on the screen, and in .everytest/last-run.json.
import { existsSync, symlinkSync } from 'node:fs';
import { basename } from 'node:path';
import { expect, test, unzip } from '../project';

/** For the shell of this system. */
const ENDS = process.platform === 'win32' ? 'echo hello& exit 2' : 'echo hello; exit 2';

const SHOP = `import { test, expect } from 'everytest';

const PAGE = \`<title>Shop</title><h1>Checkout</h1><input aria-label="Email address">
  <input type="password" aria-label="Password" value="hunter2">
  <button onclick="save()">Save order</button><button disabled>Pay now</button>\`;

test('saves', async ({ page }) => {
  await page.setContent(PAGE);
  await test.step('fill in', async () => {
    await page.getByLabel('Email address').fill('ada@example.com');
  });
  await page.getByRole('button', { name: 'Save the order' }).click({ timeout: 1000 });
});
test('is wrong in the page', async ({ page }) => {
  await page.setContent(PAGE);
  await page.getByText('Save order').click();
  await expect(page.getByRole('heading')).toHaveText('Paid', { timeout: 1000 });
});
test('compares', () => expect({ a: 1, b: [1, 2] }).toEqual({ a: 1, b: [1, 3] }));
test('runs a program', async ({ terminal }) => {
  await terminal.run('${ENDS}');
  await expect(terminal).toHaveExitCode(0, { timeout: 3000 });
});
test('never ends', async ({ terminal }) => {
  test.setTimeout(700);
  await terminal.run('cat');
  await new Promise(() => {});
});
`;

test('texts with lines are compared line by line', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test, expect } from 'everytest';
const poem = 'one\\ntwo\\nthree\\n';
test('is', () => expect(poem).toBe('one\\n2\\nthree\\n'));
test('has', () => expect(poem).toContain('four'));
`,
  });
  const { stdout } = await project.check('-j1');
  expect(about(stdout, 'is')).toContain(`
    Expected (-) and received (+)
    They differ from line 2 on:
      one
    - 2
    + two
      three
`);
  expect(about(stdout, 'has')).toContain(`
    Expected: 'four'
    Received:
      one
      two
      three
`);
});

/** Times differ from run to run. */
const timeless = (text: string) => text.replace(/\b\d+(\.\d+)?m?s\b/g, '<time>');

/** What was printed about one failure, without the empty lines around it. */
const about = (stdout: string, title: string) => {
  const [, report] = timeless(stdout).split(` › ${title}\n`);
  return report.split('\n  ✗ ')[0].split(/\n\n  \d+ failed/)[0].replace(/^\n|\n+$/g, '');
};

test('a failure says all there is to know', async ({ project }) => {
  project.write({ 'shop.spec.ts': SHOP });
  const { stdout, stderr, exitCode } = await project.check('-j1');
  expect(exitCode).toBe(1);
  expect(stderr).toBe('');
  expect(about(stdout, 'saves')).toBe(`\
    TimeoutError: page.getByRole('button', { name: 'Save the order' }).click(): no element matches

    at shop.spec.ts:12:62
        10 |     await page.getByLabel('Email address').fill('ada@example.com');
        11 |   });
    >   12 |   await page.getByRole('button', { name: 'Save the order' }).click({ timeout: 1000 });
           |                                                              ^
        13 | });

    Nothing on the page matches. The closest:
      button "Save order"

    What happened:
      ✓ page.setContent() <time>
      ✓ fill in <time>
        ✓ page.getByLabel('Email address').fill('ada@example.com') <time>
      ✗ page.getByRole('button', { name: 'Save the order' }).click() <time>

    The page then: about:blank "Shop"
      heading "Checkout"
      textbox "Email address" [value "ada@example.com"]
      textbox "Password" [value "•••"]
      button "Save order"
      button "Pay now" [disabled]

    Run it again: everytest check shop.spec.ts:7`);
  expect(about(stdout, 'is wrong in the page')).toContain(`
    Errors in the page:
      ReferenceError: save is not defined
`);
  expect(about(stdout, 'compares')).toContain(`\
    expect(received).toEqual(expected)

    Expected: { a: 1, b: [ 1, 3 ] }
    Received: { a: 1, b: [ 1, 2 ] }

    at shop.spec.ts:19:52
`);
  expect(about(stdout, 'runs a program')).toContain(`
    The terminal then: ${ENDS} (ended with exit code 2)
      hello
`);
  expect(about(stdout, 'never ends')).toContain('Test timeout of <time> exceeded.');
  expect(stdout).not.toContain('hunter2');
  expect(timeless(stdout)).toMatch(/\n  5 failed \(<time>\)\n$/);
});

test('the whole story is in a file', async ({ project }) => {
  project.write({ 'shop.spec.ts': SHOP });
  await project.check('-j1', 'shop.spec.ts:7', 'shop.spec.ts:19');
  const { totals, tests } = project.lastRun();
  expect(totals).toEqual({ passed: 0, flaky: 0, failed: 2, skipped: 0, did_not_run: 0, interrupted: 0 });
  const [saves] = tests;
  expect(saves).toMatchObject({ title: 'shop.spec.ts:7 › saves', verdict: 'failed', attempts: 1 });
  expect(saves.errors[0].location).toMatchObject({ file: project.at('shop.spec.ts'), line: 12, column: 62 });
  expect(saves.steps.map(({ title }) => title)).toEqual(['page.setContent()', 'fill in', "page.getByRole('button', { name: 'Save the order' }).click()"]);
  expect(saves.page).toMatchObject({ url: 'about:blank', title: 'Shop', similar: ['button "Save order"'] });
  expect(saves.page.outline).toHaveLength(5);
  expect(project.read('.everytest/last-run.json')).not.toContain('hunter2');
});

const MIXED = `import { test, expect } from 'everytest';
test('passes', () => { console.log('to stdout'); console.error('to stderr'); });
test('fails', () => { throw new Error('broken'); });
test('is flaky', ({}, info) => expect(info.retry).toBe(1));
test.skip('is left out', () => {});
`;

for (const [reporter, screen] of [
  ['list', ['  ✓ a.spec.ts:2 › passes <time>', '  ✗ a.spec.ts:3 › fails <time>', '  ✗ a.spec.ts:4 › is flaky <time>', '  - a.spec.ts:5 › is left out <time>', '  ✗ a.spec.ts:3 › fails (retry 1) <time>', '  ✓ a.spec.ts:4 › is flaky (retry 1) <time>']],
  ['line', ['[1/4] a.spec.ts:2 › passes', '[1/4] a.spec.ts:3 › fails', '[1/4] a.spec.ts:4 › is flaky', '[2/4] a.spec.ts:5 › is left out', '[3/4] a.spec.ts:3 › fails (retry 1)', '[4/4] a.spec.ts:4 › is flaky (retry 1)']],
  ['dot', ['·××°F±']],
] as const) {
  test(`--reporter=${reporter} on the screen`, async ({ project }) => {
    project.write({ 'a.spec.ts': MIXED });
    const ran = await project.check('-j1', '--retries=1', `--reporter=${reporter}`);
    const lines = timeless(ran.stdout).split('\n');
    expect(lines.filter((line) => screen.some((expected) => expected === line))).toEqual([...screen]);
    expect(ran.stdout).toContain('to stdout\n');
    expect(ran.stderr).toBe('to stderr\n');
    expect(timeless(ran.stdout)).toContain('1 failed, 1 flaky, 1 skipped, 1 passed (<time>)');
    expect(timeless(ran.stdout)).toContain('✗ a.spec.ts:3 › fails\n\n    broken\n');
    expect(ran.exitCode).toBe(1);
  });
}

for (const reporter of ['list', 'line', 'dot']) {
  test(`--reporter=${reporter} says once why tests were skipped`, async ({ project }) => {
    project.write({
      'a.spec.ts': `import { test } from 'everytest';
test.describe('elsewhere', () => {
  test.skip(true, 'only on a Mac');
  test('one', () => {});
  test('two', () => {});
});
test('three', () => test.skip(true, 'only on a Mac'));
test('four', () => test.fixme(true, 'waits for\\n  the server'));
test('five', () => test.skip(false, 'does not hold'));
test.skip('six', () => {});
`,
    });
    const { stdout } = await project.check('-j1', `--reporter=${reporter}`);
    expect(timeless(stdout)).toMatch(/\n\n  3 skipped: only on a Mac\n  1 skipped: waits for the server\n  1 skipped: no reason given\n\n  5 skipped, 1 passed \(<time>\)\n$/);
  });
}

test('--reporter=null and --quiet print nothing of the tests', async ({ project }) => {
  project.write({ 'a.spec.ts': MIXED });
  const { stdout } = await project.check('--reporter=null');
  expect(stdout).not.toContain('a.spec.ts');
  expect(stdout).not.toContain('skipped');
  const quiet = await project.check('--quiet', '--retries=1');
  expect(quiet.said).not.toMatch(/^to std/m);
  expect(quiet.stdout).toContain('› passes');
});

test('several reports at once, in files', async ({ project }) => {
  project.write({
    'a.spec.ts': MIXED,
    'everytest.config.ts': `export default { reporter: [['dot'], ['json', { outputFile: 'out/all.json' }], ['junit', { outputFile: 'out/all.xml' }]] };`,
  });
  const { stdout } = await project.check('-j1');
  expect(stdout).toContain('·FF°');
  expect(JSON.parse(project.read('out/all.json')).stats).toMatchObject({ expected: 1, unexpected: 2, flaky: 0, skipped: 1 });
  expect(project.read('out/all.xml')).toContain('tests="4" failures="1" skipped="1" errors="1"');
});

test('a trace of a failure, and only of that', async ({ project }) => {
  project.write({
    'shop.spec.ts': `${SHOP}test('works', async ({ page }) => { await page.setContent(PAGE); });\n`,
    'everytest.config.ts': "export default { use: { trace: 'retain-on-failure' }, reporter: [['json', { outputFile: 'all.json' }]] };",
  });
  await project.check('-g', 'saves|works');
  const [saves, works] = JSON.parse(project.read('all.json')).suites[0].specs.map((spec) => spec.tests[0].results[0].attachments);
  expect(works.filter(({ name }) => name === 'trace')).toEqual([]);
  const { path, contentType } = saves.find(({ name }) => name === 'trace');
  expect(contentType).toBe('application/zip');
  expect(existsSync(path)).toBe(true);
  const events = unzip(path, '*.trace').trim().split('\n').map((line) => JSON.parse(line));
  expect(events.some(({ type }) => type === 'context-options')).toBe(true);
  const failed = events.find(({ type, error }) => type === 'after' && error);
  expect(JSON.stringify(failed)).toContain('no element matches');
  const launched = events.find(({ method }) => method === 'launched');
  if (process.platform === 'linux') expect(launched.params.sharedMemory).toMatch(/^\//);
});

const plain = (name: string) => `import { test } from '@playwright/test';\ntest('${name}', () => {});\n`;
// Something that only Node can run.
const GAP = 'const read = () => new Response().body!.pipeThrough(new TextDecoderStream());\n';

for (const testDir of ['.', './', './tests', 'tests/', 'tests/../tests', '../project/tests', 'linked']) {
  test(`Node finds the tests of a file that is left to it, with testDir ${testDir}`, async ({ project }) => {
    const name = basename(project.directory)!;
    project.write({
      'playwright.config.ts': `export default { testDir: '${testDir.replace('project', name)}' };`,
      'tests/a.spec.ts': plain('in Rust'),
      'tests/b.spec.ts': plain('in Node') + GAP,
    });
    if (testDir === 'linked') symlinkSync(project.at('tests'), project.at('linked'));
    const { stdout, said, exitCode } = await project.check();
    expect(said).toContain('b.spec.ts:3: `TextDecoderStream`');
    expect(stdout).toContain('in Node');
    expect(stdout).toContain('  2 passed (');
    expect(exitCode).toBe(0);
  });
}

test('a file that is left to Node is found by its path with slashes', async ({ project }) => {
  project.write({ 'tests/a.spec.ts': plain('another') + GAP, 'tests/b.spec.ts': plain('in Node') + GAP });
  const { stdout, exitCode } = await project.check('tests/b.spec.ts');
  expect(stdout).toContain('in Node');
  expect(stdout).toContain('  1 passed (');
  expect(exitCode).toBe(0);
});

test('a file that is left to Node cannot come back without its tests', async ({ project }) => {
  // Whether none is there or none came back looks the same.
  project.write({ 'a.spec.ts': plain('in Rust'), 'b.spec.ts': "import '@playwright/test';\n" + GAP });
  const lost = await project.check();
  expect(lost.said).toContain('Error: EveryTest left ./b.spec.ts to Node, which found no tests in it\n');
  expect(lost.exitCode).toBe(1);
  // Tests that nobody asked for are not lost.
  project.write({ 'b.spec.ts': plain('in Node') + GAP });
  const chosen = await project.check('--grep', 'in Rust');
  expect(chosen.stdout).toContain('  1 passed (');
  expect(chosen.exitCode).toBe(0);
});
