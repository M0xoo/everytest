import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

type Row = { id: string };

/** A query as clients of databases make them: it starts once somebody waits for it, and is no promise itself. */
const query = (id: string, begun: string[] = []) => ({
  then<A, B>(done?: (row: Row) => A, failed?: (error: Error) => B) {
    begun.push(id);
    const work = id === 'none' ? Promise.reject(new Error('no such row')) : Promise.resolve({ id });
    return work.then(done, failed);
  },
});

class Query {
  constructor(private id: string) {}
  then(done: (row: Row) => void) {
    done({ id: this.id });
  }
}

test('waits for an object with a `then` of its own', async () => {
  const begun: string[] = [];
  const kept = query('kept', begun);
  expect(begun).toEqual([]);
  expect(await kept).toEqual({ id: 'kept' });
  expect(await query('called', begun)).toEqual({ id: 'called' });
  expect(begun).toEqual(['kept', 'called']);
  expect(await new Query('class')).toEqual({ id: 'class' });
  await expect((async () => query('none'))()).rejects.toThrow('no such row');
  const caught = await (async () => { try { return await query('none'); } catch (error) { return (error as Error).message; } })();
  expect(caught).toBe('no such row');
});

test('a callback gets what comes, not the object', async () => {
  expect(await query('a').then((row) => row.id)).toBe('a');
  expect(await query('b').then(async (row) => `${row.id}!`)).toBe('b!');
  expect(await (async () => query('c'))().then((row) => row.id)).toBe('c');
  expect(await Promise.resolve(query('d')).then((row) => row.id)).toBe('d');
  expect(await Promise.resolve().then(() => query('e')).then((row) => row.id)).toBe('e');
});

test('several at once', async () => {
  const queries = [query('a'), query('b')];
  expect(await Promise.all(queries)).toEqual([{ id: 'a' }, { id: 'b' }]);
  expect(await Promise.all([query('c'), 1])).toEqual([{ id: 'c' }, 1]);
  expect((await Promise.allSettled([query('none')]))[0].status).toBe('rejected');
});

const inNode = (id: string) => runInThisContext(`({ then: (done, failed) => Promise.resolve({ id: '${id}' }).then(done, failed) })`) as ReturnType<typeof query>;

test('one that Node made', async () => {
  expect(await inNode('a')).toEqual({ id: 'a' });
  expect(await inNode('b').then((row) => row.id)).toBe('b');
  expect(await inNode('c').then(async (row) => `${row.id}!`)).toBe('c!');
  expect(await Promise.all([inNode('d'), inNode('e')])).toEqual([{ id: 'd' }, { id: 'e' }]);
});
