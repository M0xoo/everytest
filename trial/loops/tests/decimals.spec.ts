import { runInThisContext } from 'node:vm';
import { test } from '@playwright/test';
const make = runInThisContext(`(count) => {
  class Decimal { get toStringTag() { return "[object Decimal]"; } constructor(value) { this.s = 1; this.e = 0; this.d = [value]; } valueOf() { return String(this.d[0]); } toString() { return String(this.d[0]); } }
  return Array.from({ length: count }, (_, at) => ({ id: at, page: 1 + at % 4, envelopeItem: { title: 'alignment-pdf' }, positionX: new Decimal(at / 7), positionY: new Decimal(at / 3), width: new Decimal(10), height: new Decimal(5) }));
}`) as (count: number) => any[];
const later = runInThisContext('(at) => new Promise((done) => setImmediate(() => done(at)))') as (at: number) => Promise<number>;
test('fields', async () => {
  const fields = make(76);
  const plain = Array.from({ length: 76 }, (_, at) => ({ page: 1 + at % 4, positionX: at / 7, positionY: at / 3, width: 10, height: 5 }));
  const times: Record<string, number> = {};
  let at = Date.now();
  await Promise.all(fields.map(async (field) => {
    const found = plain.find((f) => field.page === f.page && field.envelopeItem.title === 'alignment-pdf' && Number(field.positionX).toFixed(2) === f.positionX.toFixed(2) && Number(field.positionY).toFixed(2) === f.positionY.toFixed(2) && Number(field.width).toFixed(2) === f.width.toFixed(2));
    if (!found) throw new Error('not found');
    await later(field.id);
  }));
  times.search = Date.now() - at;
  at = Date.now();
  for (let i = 0; i < 1000; i++) Number(fields[0].positionX);
  times['Number(decimal) x1000'] = Date.now() - at;
  at = Date.now();
  for (let i = 0; i < 1000; i++) fields[0].positionX;
  times['member x1000'] = Date.now() - at;
  at = Date.now();
  for (let i = 0; i < 1000; i++) plain.find((f) => f.page === 9);
  times['find over 76 x1000'] = Date.now() - at;
  console.log('TIMES', JSON.stringify(times));
});
