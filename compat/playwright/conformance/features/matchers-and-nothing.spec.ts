import { expect, test } from '@playwright/test';

const nothing: [string, unknown][] = [['undefined', undefined], ['null', null], ['NaN', NaN], ['false', false], ['0', 0], ['an empty text', ''], ['a text', 'x'], ['an object', {}]];
const places: [string, (value: unknown) => unknown, unknown][] = [
  ['itself', value => value, undefined],
  ['in an object', value => ({ k: value, b: 1 }), { b: 1 }],
  ['deep in an object', value => ({ a: { k: value } }), { a: {} }],
  ['in a list', value => [1, value], [1]],
  ['in an object of a list', value => [{ k: value }], [{}]],
  ['in a list of an object', value => ({ a: [value] }), { a: [] }],
  ['in a set', value => new Set([{ k: value }]), new Set([{}])],
  ['in a map', value => new Map([['k', { k: value }]]), new Map([['k', {}]])],
];
const passes = (check: () => void) => {
  try {
    check();
    return true;
  } catch {
    return false;
  }
};
/** Which of a matcher and its opposite pass. */
const both = (received: any, ask: (expectation: any) => void) => [passes(() => ask(expect(received))), passes(() => ask(expect(received).not))];
const YES = [true, false];
const NO = [false, true];
/** It asks for something else, so that its opposite does not pass either. */
const WRONG = [false, false];

for (const [place, put, missing] of places) {
  test(`what is not there ${place}`, () => {
    for (const [a, received] of nothing) {
      for (const [b, expected] of nothing) {
        const names = `${a} and ${b}`;
        const answer = a === b ? YES : NO;
        expect(both(put(received), it => it.toEqual(put(expected))), names).toEqual(answer);
        expect(both(put(received), it => it.toStrictEqual(put(expected))), names).toEqual(answer);
        expect(both([put(received)], it => it.toContainEqual(put(expected))), names).toEqual(answer);
        expect(both({ z: put(received) }, it => it.toHaveProperty('z', put(expected))), names).toEqual(answer);
        if (place.endsWith('set') || place.endsWith('map')) continue;
        expect(both([put(received)], it => it.toEqual(expect.arrayContaining([put(expected)]))), names).toEqual(answer);
        expect(both({ z: put(received) }, it => it.toEqual(expect.objectContaining({ z: put(expected) }))), names).toEqual(answer);
      }
      if (place === 'itself') continue;
      const answer = received === undefined ? YES : NO;
      expect(both(put(received), it => it.toEqual(missing)), a).toEqual(answer);
      expect(both(missing, it => it.toEqual(put(received))), a).toEqual(answer);
      if (place.endsWith('set') || place.endsWith('map')) continue;
      expect(both(put(received), it => it.toStrictEqual(missing)), a).toEqual(NO);
      expect(both(missing, it => it.toStrictEqual(put(received))), a).toEqual(NO);
    }
  });
}

test('a part of an object that is not there', () => {
  for (const [a, received] of nothing) {
    for (const [b, expected] of nothing) {
      const answer = a === b || b === 'an object' ? YES : NO;
      expect(both({ k: received, b: 1 }, it => it.toMatchObject({ k: expected })), `${a} and ${b}`).toEqual(answer);
      expect(both({ a: [{ k: received, b: 1 }] }, it => it.toMatchObject({ a: [{ k: expected }] })), `${a} and ${b}`).toEqual(answer);
      if (a !== 'an object' || b !== 'an object') expect(both(received, it => it.toMatchObject(expected)), `${a} and ${b}`).toEqual(WRONG);
    }
    expect(both({}, it => it.toMatchObject({ k: received })), a).toEqual(NO);
    expect(both({ k: received }, it => it.toMatchObject({})), a).toEqual(YES);
  }
  expect(both(new Error('x'), it => it.toMatchObject({ message: 'x' }))).toEqual(YES);
});

test('a number that is none', () => {
  for (const name of ['toBeCloseTo', 'toBeGreaterThan', 'toBeGreaterThanOrEqual', 'toBeLessThan', 'toBeLessThanOrEqual']) {
    for (const [what, value] of nothing) {
      if (typeof value === 'number') continue;
      expect(both(value, it => it[name](1)), `${what} ${name}`).toEqual(WRONG);
      expect(both(1, it => it[name](value)), `${name} ${what}`).toEqual(WRONG);
    }
    expect(both(NaN, it => it[name](1)), name).toEqual(NO);
    expect(both(1, it => it[name](NaN)), name).toEqual(NO);
  }
  for (const [what, value] of nothing) {
    if (value !== 0) expect(both([], it => it.toHaveLength(value)), what).toEqual(WRONG);
    if (typeof value !== 'string') expect(both(value, it => it.toHaveLength(0)), what).toEqual(WRONG);
  }
});

test('a text that is none', () => {
  for (const [what, value] of nothing) {
    if (typeof value === 'string') continue;
    expect(both(value, it => it.toMatch('x')), what).toEqual(WRONG);
    expect(both('undefined null NaN false 0', it => it.toMatch(value)), what).toEqual(WRONG);
    expect(both('undefined null NaN false 0', it => it.toContain(value)), what).toEqual(WRONG);
    expect(both(value, it => it.toContain('x')), what).toEqual(WRONG);
    expect(both([value], it => it.toContain(value)), what).toEqual(Number.isNaN(value) ? NO : YES);
  }
});

test('a property that is not there', () => {
  for (const value of [undefined, null]) expect(both(value, it => it.toHaveProperty('k'))).toEqual(WRONG);
  for (const value of [NaN, false, 0, '', {}, []]) expect(both(value, it => it.toHaveProperty('k'))).toEqual(NO);
  for (const path of [undefined, null, 0]) expect(both({}, it => it.toHaveProperty(path))).toEqual(WRONG);
  expect(both({ k: undefined }, it => it.toHaveProperty('k'))).toEqual(YES);
  expect(both({ k: undefined }, it => it.toHaveProperty('k', null))).toEqual(NO);
  expect(both({}, it => it.toHaveProperty(''))).toEqual(NO);
});

test('what stands for others, and what is not there', () => {
  const fits = (value: unknown, one: unknown) => both(value, it => it.toEqual(one));
  for (const [what, value] of nothing) {
    const isThere = value !== undefined && value !== null;
    expect(fits(value, expect.anything()), what).toEqual(isThere ? YES : NO);
    expect(fits({ k: value }, { k: expect.anything() }), what).toEqual(isThere ? YES : NO);
    expect(fits(value, expect.any(Number)), what).toEqual(typeof value === 'number' ? YES : NO);
    expect(fits(value, expect.any(Object)), what).toEqual(typeof value === 'object' ? YES : NO);
    expect(fits(value, expect.arrayContaining([])), what).toEqual(YES);
    expect(fits(value, expect.not.arrayContaining([1])), what).toEqual(YES);
    expect(fits(value, expect.not.objectContaining({ z: 1 })), what).toEqual(typeof value === 'object' ? YES : NO);
    expect(fits(value, expect.not.stringContaining('z')), what).toEqual(YES);
    expect(fits(value, expect.closeTo(0)), what).toEqual(value === 0 ? YES : NO);
  }
  expect(fits({}, { k: expect.anything() })).toEqual(NO);
  expect(fits({}, { k: expect.not.stringContaining('z') })).toEqual(YES);
  const made: any[] = [expect.any, expect.arrayContaining, expect.objectContaining, expect.stringContaining, expect.stringMatching, expect.closeTo];
  for (const make of made) expect(both({}, it => it.toEqual(make(undefined)))).toEqual(WRONG);
});

test('a thrown value that is no error', () => {
  const throws = (value: unknown, ...asked: unknown[]) => both(() => { throw value; }, it => it.toThrow(...asked));
  for (const [what, value] of nothing) {
    expect(throws(value), what).toEqual(YES);
    expect(throws(value, String(value)), what).toEqual(YES);
    expect(throws(value, 'z'), what).toEqual(NO);
    expect(throws(value, Error), what).toEqual(NO);
    if (value !== undefined && value !== null) expect(throws(value, new Error('z')), what).toEqual(NO);
    expect(both(value, it => it.toThrow()), what).toEqual(WRONG);
  }
  for (const asked of [null, NaN, false, 0]) {
    expect(throws(new Error(String(asked)), asked), String(asked)).toEqual(WRONG);
    expect(both(() => {}, it => it.toThrow(asked)), String(asked)).toEqual(WRONG);
  }
  expect(throws(new Error('x'), new TypeError('x'))).toEqual(NO);
  expect(throws('x', new Error('x'))).toEqual(NO);
  expect(throws('x', {})).toEqual(NO);
  for (const asked of [undefined, null, 'Error']) expect(both(new Error('x'), it => it.toBeInstanceOf(asked)), String(asked)).toEqual(WRONG);
});

test('a promise that rejects with something that is no error', async () => {
  const fails = async (ask: () => Promise<void>) => ask().then(() => false, () => true);
  expect(await fails(() => expect(Promise.reject('x')).rejects.toThrow())).toBe(true);
  expect(await fails(() => expect(Promise.reject(undefined)).rejects.toThrow())).toBe(true);
  await expect(Promise.reject(new Error('x'))).rejects.toThrow('x');
});
