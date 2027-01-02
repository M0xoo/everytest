import { test, expect } from '@playwright/test';
import { count, counts, Shelf } from './support/shelf';

let shelf: Shelf;
test.beforeEach(() => {
  shelf = new Shelf();
});

test('sees what a helper does later to an object it answered', () => {
  const entry = shelf.add('a');
  const { list } = entry;
  shelf.push('a', 1, 2);
  expect(entry.list).toEqual([1, 2]);
  expect(list).toEqual([1, 2]);
  shelf.push('a', 3);
  shelf.turnAround('a');
  expect(list).toEqual([3, 2, 1]);
  shelf.replace('a', [7]);
  expect(entry).toEqual({ name: 'a', list: [7] });
  expect(list).toEqual([3, 2, 1]);
});

test('gets the same object each time', () => {
  const entry = shelf.add('a');
  expect(shelf.get('a')).toBe(entry);
  expect(shelf.get('a').list).toBe(entry.list);
  expect(shelf.get('a') === shelf.add('b')).toBe(false);
  expect(new Set([entry, shelf.get('a'), shelf.get('b')]).size).toBe(2);
});

test('shows a helper what the test does to an object of it', () => {
  const entry = shelf.add('a');
  entry.list.push(4);
  entry.note = 'mine';
  entry.inner = { deep: 1 };
  expect(shelf.written('a')).toBe('{"name":"a","list":[4],"note":"mine","inner":{"deep":1}}');
  entry.inner.deep = 2;
  delete entry.note;
  entry.list.unshift(3);
  expect(shelf.written('a')).toBe('{"name":"a","list":[3,4],"inner":{"deep":2}}');
  entry.list.length = 0;
  shelf.push('a', 9);
  expect(entry).toEqual({ name: 'a', list: [9], inner: { deep: 2 } });
});

test('shares an object of the test with a helper', () => {
  const options: { found: string[]; count?: number; old?: boolean } = { found: [], old: true };
  const { found } = options;
  shelf.fill(options);
  expect(options).toEqual({ found: ['one', 'two'], count: 2 });
  expect('old' in options).toBe(false);
  expect(found).toBe(options.found);
  shelf.keep(options);
  options.found.pop();
  expect(shelf.kept.found).toEqual(['one']);
  expect(shelf.kept).toBe(options);
  expect(shelf.isKept(options)).toBe(true);
  expect(shelf.isKept({ ...options })).toBe(false);
});

test('shares maps, sets, dates and addresses of the test', () => {
  const given = { map: new Map([['a', { n: 1 }]]), set: new Set([1]), date: new Date(0), url: new URL('http://localhost/a') };
  const inner = given.map.get('a')!;
  shelf.keep(given);
  given.map.set('b', { n: 2 });
  given.set.add(2);
  given.date.setTime(5);
  given.url.pathname = '/b';
  inner.n = 3;
  expect(shelf.kept).toBe(given);
  expect(shelf.kept.map).toBe(given.map);
  shelf.keep(given.map);
  expect(shelf.kept.size).toBe(2);
  expect(shelf.kept.get('a')).toBe(inner);
  shelf.kept.delete('a');
  expect([...given.map.keys()]).toEqual(['b']);
  shelf.keep(given.date);
  shelf.kept.setTime(7);
  expect(given.date.getTime()).toBe(7);
  shelf.keep(given.url);
  expect(shelf.kept.href).toBe('http://localhost/b');
});

test('knows an object that holds itself', () => {
  const entry = shelf.add('a');
  shelf.tie('a');
  expect(entry.self).toBe(entry);
  expect(entry.self!.self!.name).toBe('a');
  const ring: any = { name: 'ring' };
  ring.next = { back: ring };
  shelf.keep(ring);
  expect(shelf.kept.next.back).toBe(ring);
  ring.next.name = 'next';
  expect(shelf.kept.next.name).toBe('next');
});

test('keeps functions in objects', () => {
  const add = (a: number, b: number) => a + b;
  const given = { add, calls: 0, more() { this.calls += 1; return this.calls; } };
  shelf.keep(given);
  expect(shelf.kept.add).toBe(add);
  expect(shelf.kept.more()).toBe(1);
  expect(given.calls).toBe(1);
});

test('shares what a helper gives a function of the test', async () => {
  const entry = shelf.add('a');
  let told: unknown;
  expect(shelf.tell((given) => { told = given; given.list.push(1); }, 'a')).toBe(1);
  expect(told).toBe(entry);
  expect(await shelf.tellLater(async (given) => {
    given.list.push(2);
    await new Promise((resolve) => setTimeout(resolve, 5));
    entry.list.push(3);
  }, 'a')).toBe(3);
  expect(entry.list).toEqual([1, 2, 3]);
});

test('sees what happens in a helper while the test waits', async ({ page }) => {
  const { paths } = shelf;
  const address = await shelf.listen();
  await page.goto(`${address}/first`);
  expect(paths).toContain('/first');
  const texts: string[] = [];
  shelf.soon(texts, 'later');
  expect(texts).toEqual([]);
  await expect.poll(() => texts.length).toBe(1);
  shelf.soon(texts, 'again');
  await page.waitForTimeout(100);
  expect(texts).toEqual(['later', 'again']);
  shelf.soon(texts, 'last');
  await expect(async () => expect(texts).toHaveLength(3)).toPass();
  shelf.close();
});

test('calls listeners in the order of what they hear', async ({ page }) => {
  const entry = shelf.add('a');
  const heard: string[] = [];
  page.on('console', (message) => heard.push(message.text()));
  const texts = Array.from({ length: 1000 }, (_, at) => `${at}`);
  await page.evaluate(async (texts) => {
    const { port1, port2 } = new MessageChannel();
    for (const text of texts) {
      console.log(text);
      await new Promise((resolve) => {
        port1.onmessage = resolve;
        port2.postMessage(null);
      });
    }
  }, texts);
  await expect.poll(() => heard.length).toBe(1000);
  expect(heard.filter((text, at) => text !== texts[at])).toEqual([]);
  expect(entry.list).toEqual([]);
});

test('shares what a module exports and answers', () => {
  const before = counts.calls;
  const answer = count('x');
  expect(answer).toBe(counts);
  expect(counts.calls).toBe(before + 1);
  answer.names.length = 0;
  expect(count('y').names).toEqual(['y']);
});

test('finds again what it let go of', () => {
  for (let at = 0; at < 200; at += 1) shelf.add(`${at}`).list.push(at);
  for (let at = 0; at < 200; at += 1) expect(shelf.get(`${at}`).list).toEqual([at]);
  for (let at = 0; at < 200; at += 1) shelf.keep({ at });
  expect(shelf.kept).toEqual({ at: 199 });
  shelf.kept.at = 1;
  expect(shelf.kept.at).toBe(1);
});
