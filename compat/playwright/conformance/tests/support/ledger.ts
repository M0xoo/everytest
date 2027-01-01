import { gzipSync } from 'node:zlib';

/** What a project keeps in a module, next to functions that only Node can run. */
export const ledger: any = { entries: [{ name: 'first', tags: ['a'], amount: 1 }], opened: new Date(0), balance: NaN, left: 0 };
export const catalog = Array.from({ length: 5000 }, (_, at) => ({ id: at, name: `item ${at}`, price: at / 4, tags: ['new', 'sold'], size: { width: at, height: 1 } }));

export const packedSize = (text: string) => gzipSync(text).length;
export const change = (how: string) => {
  const [entry] = ledger.entries;
  if (how === 'tag') entry.tags.push('b');
  else if (how === 'rename') { delete entry.name; entry.name = 'second'; }
  else if (how === 'date') ledger.opened.setTime(86_400_000);
  else if (how === 'zero') ledger.left = -0;
  else if (how === 'last') catalog[4999].size.height = 2;
};
export const seen = () => JSON.stringify([ledger.entries, ledger.opened, Object.is(ledger.left, -0), catalog.at(-1)?.size, catalog.length]);
