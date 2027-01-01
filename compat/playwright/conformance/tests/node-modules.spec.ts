import { expect, test } from '@playwright/test';
import { catalog, change, ledger, packedSize, seen } from './support/ledger';

test('a module in Node and the test see what the other changes in its objects', () => {
  change('tag');
  expect(ledger.entries[0].tags).toEqual(['a', 'b']);
  change('rename');
  expect(Object.keys(ledger.entries[0])).toEqual(['tags', 'amount', 'name']);
  change('date');
  expect(ledger.opened.getTime()).toBe(86_400_000);
  change('zero');
  expect(ledger.left).toBe(-0);
  change('last');
  expect(catalog[4999].size).toEqual({ width: 4999, height: 2 });

  ledger.entries[0].tags[1] = 'c';
  expect(seen()).toBe('[[{"tags":["a","c"],"amount":1,"name":"second"}],"1970-01-02T00:00:00.000Z",true,{"width":4999,"height":2},5000]');
  ledger.left = 0;
  ledger.entries.push({ name: 'third' });
  catalog[4999].size.width = 7;
  catalog.pop();
  expect(seen()).toBe('[[{"tags":["a","c"],"amount":1,"name":"second"},{"name":"third"}],"1970-01-02T00:00:00.000Z",false,{"width":4998,"height":1},4999]');
});

test('many small calls of a module that also has a large list', () => {
  let sum = 0;
  for (let at = 0; at < 300; at++) sum += packedSize('x') > 0 ? 1 : 0;
  expect(sum).toBe(300);
});
