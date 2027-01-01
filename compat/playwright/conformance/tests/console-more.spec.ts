import { expect, test } from '@playwright/test';
test('texts', async ({ page }) => {
  const all: string[] = [];
  page.on('console', (message) => all.push(`${message.type()} ${message.text()}`));
  await page.goto('data:text/html,x');
  const epoch = await page.evaluate(() => new Date(0).toString());
  await page.evaluate(() => {
    console.log(
      'a',
      { a: 1, b: 'x', c: null, d: { e: 1 }, f: [1] },
      [1, 'two', , 4, , , 7],
      new Date(0),
      /x/g,
      null,
      undefined,
      -0,
      NaN,
      10n,
    );
    console.warn(
      new Map([[1, 2]]),
      new (class Foo {
        a = 1;
      })(),
      () => 1,
      Symbol('s'),
      document.body,
    );
    console.error(new Error('no').message, true);
    console.table([1]);
    console.log([]);
    console.log({});
  });
  expect(all).toEqual([
    `log a {a: 1, b: x, c: null, d: Object, f: Array(1)} [1, two, empty, 4, empty x 2, 7] ${epoch} /x/g null undefined 0 NaN undefined`,
    'warning Map(1) Foo () => 1 Symbol(s) JSHandle@node',
    'error no true',
    'table [1]',
    'log []',
    'log {}',
  ]);
});
test('buffers', () => {
  const bytes = Buffer.from([1, 2, 250]);
  expect(bytes.map((byte) => byte * 2)).toEqual(Buffer.from([2, 4, 244]));
  expect(bytes.filter((byte) => byte > 1).length).toBe(2);
  expect(bytes.reduce((a, b) => a + b, 0)).toBe(253);
  expect([...bytes.map((byte) => byte ^ 1)]).toEqual([0, 3, 251]);
  expect(bytes.indexOf(2)).toBe(1);
  expect(bytes.join('-')).toBe('1-2-250');
  expect(bytes.every((byte) => byte > 0)).toBe(true);
});
for (let i = 0; i < 12; i++)
  test(`heard before the step is over ${i}`, async ({ page }) => {
    const all: string[] = [];
    page.on('console', (message) => all.push(message.text()));
    if (i % 2) await page.goto('data:text/html,x');
    await page.evaluate(() => console.log('one', { a: 1 }));
    expect(all).toEqual(['one {a: 1}']);
  });
