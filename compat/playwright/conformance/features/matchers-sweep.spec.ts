import { expect, test } from '@playwright/test';

// What each matcher says of values that are easily taken for one another. The names of the files say it, which are compared
// with those that Playwright leaves: a letter for each pair, `y` where the check passes.
const VALUES: unknown[] = [undefined, null, NaN, false, 0, -0, '', 'x', 1, {}, [], { k: undefined }];
const PLACES: [string, (value: unknown) => unknown, () => unknown][] = [
  ['field', value => ({ k: value }), () => ({})],
  ['one of two fields', value => ({ k: value, b: 1 }), () => ({ b: 1 })],
  ['deep field', value => ({ a: { k: value } }), () => ({ a: {} })],
  ['list', value => [value], () => []],
  ['end of a list', value => [1, value], () => [1]],
  ['field in a list', value => [{ k: value }], () => [{}]],
  ['list in a field', value => ({ a: [value] }), () => ({ a: [] })],
  ['set', value => new Set([value]), () => new Set()],
  ['map', value => new Map([['k', value]]), () => new Map()],
  ['field in a set', value => new Set([{ k: value }]), () => new Set([{}])],
  ['field in a map', value => new Map([['k', { k: value }]]), () => new Map([['k', {}]])],
];
const MORE: unknown[] = [...VALUES, [undefined], [NaN], [null], new Error('x')];

type Ask = (received: any, expected: any) => void;
const ANYWHERE: [string, Ask][] = [
  ['toEqual', (a, b) => expect(a).toEqual(b)],
  ['not.toEqual', (a, b) => expect(a).not.toEqual(b)],
  ['toStrictEqual', (a, b) => expect(a).toStrictEqual(b)],
  ['not.toStrictEqual', (a, b) => expect(a).not.toStrictEqual(b)],
  ['toMatchObject', (a, b) => expect(a).toMatchObject(b)],
  ['not.toMatchObject', (a, b) => expect(a).not.toMatchObject(b)],
  ['toContainEqual', (a, b) => expect([a]).toContainEqual(b)],
  ['not.toContainEqual', (a, b) => expect([a]).not.toContainEqual(b)],
  ['toHaveProperty', (a, b) => expect({ z: a }).toHaveProperty('z', b)],
  ['not.toHaveProperty', (a, b) => expect({ z: a }).not.toHaveProperty('z', b)],
];
// Playwright takes any two sets and any two maps as equal in these.
const NOT_IN_SETS: [string, Ask][] = [
  ['objectContaining', (a, b) => expect({ z: a }).toEqual(expect.objectContaining({ z: b }))],
  ['not.objectContaining', (a, b) => expect({ z: a }).toEqual(expect.not.objectContaining({ z: b }))],
  ['arrayContaining', (a, b) => expect([a]).toEqual(expect.arrayContaining([b]))],
  ['not.arrayContaining', (a, b) => expect([a]).toEqual(expect.not.arrayContaining([b]))],
];
const PAIRS: [string, Ask][] = [
  ['toBe', (a, b) => expect(a).toBe(b)],
  ['not.toBe', (a, b) => expect(a).not.toBe(b)],
  ['toContain', (a, b) => expect(a).toContain(b)],
  ['not.toContain', (a, b) => expect(a).not.toContain(b)],
  ['toContain in a list', (a, b) => expect([a]).toContain(b)],
  ['not.toContain in a list', (a, b) => expect([a]).not.toContain(b)],
  ['toContain in a set', (a, b) => expect(new Set([a])).toContain(b)],
  ['not.toContainEqual', (a, b) => expect(a).not.toContainEqual(b)],
  ['toHaveLength', (a, b) => expect(a).toHaveLength(b)],
  ['not.toHaveLength', (a, b) => expect(a).not.toHaveLength(b)],
  ['toBeCloseTo', (a, b) => expect(a).toBeCloseTo(b)],
  ['not.toBeCloseTo', (a, b) => expect(a).not.toBeCloseTo(b)],
  ['toBeGreaterThan', (a, b) => expect(a).toBeGreaterThan(b)],
  ['not.toBeGreaterThan', (a, b) => expect(a).not.toBeGreaterThan(b)],
  ['toBeGreaterThanOrEqual', (a, b) => expect(a).toBeGreaterThanOrEqual(b)],
  ['toBeLessThan', (a, b) => expect(a).toBeLessThan(b)],
  ['not.toBeLessThan', (a, b) => expect(a).not.toBeLessThan(b)],
  ['toBeLessThanOrEqual', (a, b) => expect(a).toBeLessThanOrEqual(b)],
  // Playwright itself fails at an error that is expected where nothing was thrown.
  ['toThrow', (a, b) => a != null && expect(() => { throw a; }).toThrow(b)],
  ['not.toThrow', (a, b) => a != null && expect(() => { throw a; }).not.toThrow(b)],
];
const ALONE: [string, (received: any) => void][] = [
  ['toBeDefined', a => expect(a).toBeDefined()],
  ['toBeUndefined', a => expect(a).toBeUndefined()],
  ['toBeNull', a => expect(a).toBeNull()],
  ['toBeNaN', a => expect(a).toBeNaN()],
  ['toBeTruthy', a => expect(a).toBeTruthy()],
  ['toBeFalsy', a => expect(a).toBeFalsy()],
  ['toHaveProperty', a => expect(a).toHaveProperty('k')],
  ['not.toHaveProperty', a => expect(a).not.toHaveProperty('k')],
  ['toHaveProperty undefined', a => expect(a).toHaveProperty('k', undefined)],
  ['toMatch', a => expect(a).toMatch('x')],
  ['not.toMatch', a => expect(a).not.toMatch('x')],
  ['anything', a => expect(a).toEqual(expect.anything())],
  ['a field of anything', a => expect({ k: a }).toEqual({ k: expect.anything() })],
  ['not a field of anything', a => expect({ k: a }).not.toEqual({ k: expect.anything() })],
  ['a part with anything', a => expect({ k: a }).toMatchObject({ k: expect.anything() })],
  ['stringContaining', a => expect(a).toEqual(expect.stringContaining('x'))],
  ['not.stringContaining', a => expect(a).toEqual(expect.not.stringContaining('x'))],
  ['stringMatching', a => expect(a).toEqual(expect.stringMatching('x'))],
  ['not.stringMatching', a => expect(a).toEqual(expect.not.stringMatching('x'))],
  ['closeTo', a => expect(a).toEqual(expect.closeTo(1))],
  ['any Number', a => expect(a).toEqual(expect.any(Number))],
  ['any String', a => expect(a).toEqual(expect.any(String))],
  ['any Object', a => expect(a).toEqual(expect.any(Object))],
  ['any Boolean', a => expect(a).toEqual(expect.any(Boolean))],
  ['any Array', a => expect(a).toEqual(expect.any(Array))],
  ['any Function', a => expect(a).toEqual(expect.any(Function))],
  ['toBeInstanceOf Object', a => expect(a).toBeInstanceOf(Object)],
  ['not.toBeInstanceOf Object', a => expect(a).not.toBeInstanceOf(Object)],
  ['toBeInstanceOf Array', a => expect(a).toBeInstanceOf(Array)],
];

const letter = (ask: () => void) => {
  try {
    ask();
    return 'y';
  } catch {
    return 'n';
  }
};
const letters = (values: unknown[], ask: Ask) => values.map(a => values.map(b => letter(() => ask(a, b))).join('')).join(' ');
const say = (place: string, answers: string) => test.info().attach(`${place}: ${answers}`, { body: '', contentType: 'text/plain' });

test.describe.configure({ mode: 'parallel' });

for (const [name, ask] of [...ANYWHERE, ...NOT_IN_SETS]) {
  test(`${name} of values in each place`, async () => {
    await say('itself', letters(VALUES, ask));
    for (const [place, put, missing] of PLACES) {
      if (/set|map/.test(place) && NOT_IN_SETS.some(([other]) => other === name)) continue;
      await say(place, letters([...VALUES.map(put), missing()], ask));
    }
  });
}

for (const [name, ask] of PAIRS) {
  test(`${name} of two values`, () => say('pairs', letters(MORE, ask)));
}

test('each value alone', async () => {
  for (const [name, ask] of ALONE) await say(name, MORE.map(value => letter(() => ask(value))).join(''));
});
