// The speed board says who is faster by one rule, whoever it is.
import { compared, range } from '../../bench/board.mjs';
import { expect, test } from '../project';

/** So many rounds around a second, with a slow one among them. */
const rounds = (count: number, times = 1) => Array.from({ length: count }, (_, i) => (i === 3 ? 1.5 : 1 + (i % 5) / 50) * times);
const result = (tool: number[], everytest: number[]) => compared({ tool: range(tool), everytest: range(everytest) });

test('with many rounds, each is compared with its pair, for and against us', () => {
  expect(result(rounds(20), rounds(20, 0.95))).toBe('faster');
  expect(result(rounds(20), rounds(20, 1.05))).toBe('slower');
  expect(result(rounds(20), rounds(20).reverse())).toBe('even');
});

test('with few rounds, no median may be among the rounds of the other', () => {
  expect(result(rounds(5), rounds(5, 0.95))).toBe('even');
  expect(result(rounds(5), rounds(5, 0.5))).toBe('faster');
  expect(result(rounds(5), rounds(5, 2))).toBe('slower');
});

test('many rounds without their times are no result', () => {
  expect(() => compared({ tool: { rounds: 20, median: 2, low: 2, high: 2 }, everytest: { rounds: 20, median: 1, low: 1, high: 1 } })).toThrow('needs the seconds of each round');
});
