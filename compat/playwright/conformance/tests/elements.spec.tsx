import test, { expect } from '@playwright/test';
import { Card, caught, hello, id, isElement, later, numbered, outline, Part, strict } from './support/cards';

test('elements are plain data', () => {
  const rest = { c: 1, d: [2] };
  const element: any = (
    <Card title="a &lt; b" key="k" {...rest}>
      first line
      second line <i id="x">{1 + 1}</i>
      {/* nothing */}
    </Card>
  );
  expect(element.key).toBe('k');
  expect(element.props).toEqual({
    title: 'a < b',
    c: 1,
    d: [2],
    children: ['first line second line ', expect.objectContaining({ type: 'i', props: { id: 'x', children: 2 } })],
  });
  expect((<input disabled />) as any).toMatchObject({ type: 'input', props: { disabled: true } });
  expect((<>{'one'}</>) as any).toMatchObject({ props: { children: 'one' } });
});

test('elements of a library', () => {
  expect(id()).toBe(36);
  expect(isElement(hello)).toBe(true);
  expect(isElement(<Card title="mine" />)).toBe(true);
  expect(outline(hello)).toBe('Card{"title":"Hello & welcome","value":1}[b{}["one"],", two",Fragment{}[]]');
  expect(outline(<Part.wheel size={2}>{<Part.tyre />}</Part.wheel>)).toBe('wheel{"size":2}[tyre{}[]]');
});

test('a library answers with a strict proxy', () => {
  const { names, count } = strict();
  expect(count).toBe(1);
  expect(names.a).toBe(1);
});

test('a library calls functions of the test', async ({ page }) => {
  let calls = 0;
  expect(numbered(3, (at) => `${at}:${calls++}`)).toBe('0:0,1:1,2:2');
  expect(calls).toBe(3);
  expect(caught(() => 'well')).toBe('answered well');
  expect(
    caught(() => {
      throw new Error('no');
    }),
  ).toBe('caught no');
  // While it is asked itself, too.
  expect(numbered(2, (at) => numbered(at + 1, (inner) => `${at}${inner}`))).toBe('00,10,11');
  expect(numbered(3, () => 'x'.repeat(100_000))).toHaveLength(300_002);
  expect(await later(() => page.evaluate(() => 'page'))).toBe('page');
  expect(await later(async () => 'async')).toBe('async');
});
