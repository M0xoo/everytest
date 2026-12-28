import { test, expect } from 'everytest';

test('creates, changes and deletes', async ({ request }) => {
  const created = await request.post('/todos', { data: { title: 'Write tests' } });
  expect(created.status()).toBe(201);
  const { id } = await created.json();
  expect(await created.json()).toEqual({ id: expect.any(Number), title: 'Write tests', done: false });

  await expect(await request.patch(`/todos/${id}`, { data: { done: true } })).toBeOK();
  expect(await (await request.get('/todos', { params: { done: true } })).json()).toContainEqual({ id, title: 'Write tests', done: true });

  expect((await request.delete(`/todos/${id}`)).status()).toBe(204);
  const gone = await request.get(`/todos/${id}`);
  expect(gone.status()).toBe(404);
  expect(await gone.json()).toMatchObject({ error: 'no such todo' });
});

test('says what is wrong', async ({ request }) => {
  const answer = await request.post('/todos', { data: {} });
  await expect(answer).not.toBeOK();
  expect(answer.headers()['content-type']).toBe('application/json');
  expect(await answer.text()).toContain('title is missing');
});

test('lets nobody in without a token', async ({ playwright }) => {
  const stranger = await playwright.request.newContext({ baseURL: 'http://localhost:4311', extraHTTPHeaders: {} });
  expect((await stranger.get('/health')).status()).toBe(200);
  expect((await stranger.get('/todos')).status()).toBe(401);
  await stranger.dispose();
});

test('answers fast', async ({ request }) => {
  const began = Date.now();
  await Promise.all(Array.from({ length: 50 }, () => request.get('/health')));
  expect(Date.now() - began).toBeLessThan(1000);
});
