import { Buffer as NodeBuffer } from 'node:buffer';
import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

const inNode = (source: string) => runInThisContext(source);
const fill = inNode('(buffer, value) => { buffer.fill(value); }') as (buffer: Buffer, value: number) => void;
const made = (size: number): Buffer => inNode('(size) => process.getBuiltinModule("node:buffer").Buffer.alloc(size, 1)')(size);

test('what Node writes into its own buffer is seen', () => {
  const buffer = made(4);
  const part = buffer.subarray(1, 3);
  expect([buffer[0], buffer.toString('hex'), part.toString('hex')]).toEqual([1, '01010101', '0101']);
  fill(buffer, 99);
  expect([buffer[0], buffer.toString('hex'), part.toString('hex')]).toEqual([99, '63636363', '6363']);
  fill(part, 5);
  expect(buffer.toString('hex')).toBe('63050563');
});

test('what Node writes into a buffer of the test is seen', () => {
  const buffer = Buffer.alloc(4);
  fill(buffer, 7);
  expect(buffer.toString('hex')).toBe('07070707');
  fill(buffer, 8);
  expect(buffer.toString('hex')).toBe('08080808');
});

test('what Node writes later is seen after a wait', async () => {
  const buffer = made(2);
  const later = inNode('(buffer) => new Promise((done) => setTimeout(() => { buffer[1] = 3; done(); }, 20))') as (buffer: Buffer) => Promise<void>;
  await later(buffer);
  expect([...buffer]).toEqual([1, 3]);
});

test('a buffer stays the same one', () => {
  const keeper = inNode('(() => { let kept; return { keep: (buffer) => { kept = buffer; }, give: () => kept, is: (buffer) => buffer === kept }; })()') as {
    keep(buffer: Buffer): void;
    give(): Buffer;
    is(buffer: Buffer): boolean;
  };
  for (const buffer of [made(3), Buffer.from('abc')]) {
    keeper.keep(buffer);
    expect([keeper.is(buffer), keeper.give() === buffer, NodeBuffer.isBuffer(keeper.give())]).toEqual([true, true, true]);
  }
});
