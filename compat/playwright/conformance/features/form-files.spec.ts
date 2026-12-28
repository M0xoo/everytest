import { expect, test } from '@playwright/test';

test('form data', async () => {
  const form = new FormData();
  form.append('a', '1');
  form.append('a', '2');
  form.set('file', new File(['hello'], 'a.txt', { type: 'text/plain' }));
  expect(form.getAll('a')).toEqual(['1', '2']);
  expect(form.has('b')).toBe(false);
  const file = form.get('file') as File;
  expect([file.name, file.size, file.type, await file.text()]).toEqual(['a.txt', 5, 'text/plain', 'hello']);
  expect([...form.keys()]).toEqual(['a', 'a', 'file']);
});
