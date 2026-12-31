import { expect, test, type APIRequestContext } from '@playwright/test';

const create = async (request: APIRequestContext, title: string) => (await request.post('/todos', { data: { title } })).json();

test('creates a todo', async ({ request }) => {
  const created = await request.post('/todos', { data: { title: 'Buy milk' } });
  expect(created.status()).toBe(201);
  expect(await created.json()).toEqual({ id: expect.any(Number), title: 'Buy milk', done: false });
});

test('changes a todo', async ({ request }) => {
  const { id } = await create(request, 'Walk the dog');
  await expect(await request.patch(`/todos/${id}`, { data: { done: true } })).toBeOK();
  const changed = await request.get(`/todos/${id}`);
  expect(await changed.json()).toEqual({ id, title: 'Walk the dog', done: true }); // changed
});

test('deletes a todo', async ({ request }) => {
  const { id } = await create(request, 'Read a book');
  expect((await request.delete(`/todos/${id}`)).status()).toBe(204);
  expect((await request.get(`/todos/${id}`)).status()).toBe(404);
});

test('lists only what is done', async ({ request }) => {
  const { id } = await create(request, 'Water the plants');
  await request.patch(`/todos/${id}`, { data: { done: true } });
  const listed = await (await request.get('/todos', { params: { done: true } })).json();
  expect(listed).toContainEqual({ id, title: 'Water the plants', done: true });
});

test('says that a title is missing', async ({ request }) => {
  const answer = await request.post('/todos', { data: {} });
  expect(answer.status()).toBe(422);
  expect(await answer.json()).toEqual({ error: 'title is missing' });
});

test('lets nobody in without a token', async ({ playwright }) => {
  const stranger = await playwright.request.newContext({ baseURL: 'http://127.0.0.1:4311', extraHTTPHeaders: {} });
  expect((await stranger.get('/todos')).status()).toBe(401);
  await stranger.dispose();
});

test('does not find what is not there', async ({ request }) => {
  const answer = await request.get('/todos/999999');
  expect(answer.status()).toBe(404);
  expect(await answer.json()).toEqual({ error: 'no such todo' });
});

test('answers in JSON', async ({ request }) => {
  const answer = await request.get('/health');
  await expect(answer).toBeOK();
  expect(answer.headers()['content-type']).toBe('application/json');
});
