import { test, expect, request as api } from '@playwright/test';

test.describe.configure({ mode: 'parallel' });

const echo = async (response: import('@playwright/test').APIResponse) => {
  await expect(response).toBeOK();
  return response.json();
};

test('sends every kind of body', async ({ request }) => {
  expect(await echo(await request.get('/api/echo'))).toMatchObject({ method: 'GET', type: null, body: '' });
  expect(await echo(await request.post('/api/echo', { data: { a: 1 } }))).toMatchObject({ method: 'POST', type: 'application/json', body: '{"a":1}' });
  expect(await echo(await request.put('/api/echo', { data: 'plain' }))).toMatchObject({ method: 'PUT', type: 'application/octet-stream', body: 'plain' });
  expect(await echo(await request.patch('/api/echo', { data: 'text', headers: { 'Content-Type': 'application/json' } }))).toMatchObject({ body: '"text"' });
  expect(await echo(await request.patch('/api/echo', { data: '{"b":2}', headers: { 'content-type': 'application/json' } }))).toMatchObject({ body: '{"b":2}' });
  expect(await echo(await request.post('/api/echo', { data: Buffer.from('raw') }))).toMatchObject({ type: 'application/octet-stream', body: 'raw' });
  expect(await echo(await request.post('/api/echo', { form: { a: 'x y', b: 2 } }))).toMatchObject({ type: 'application/x-www-form-urlencoded', body: 'a=x+y&b=2' });
  expect(await echo(await request.delete('/api/echo'))).toMatchObject({ method: 'DELETE', body: '' });
  expect(await echo(await request.fetch('/api/echo', { method: 'post', data: [1, true] }))).toMatchObject({ method: 'POST', body: '[1,true]' });
});

test('uploads files', async ({ request }) => {
  const file = { name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('content') };
  const fromObject = await echo(await request.post('/api/echo', { multipart: { title: 'T', file } }));
  const form = new FormData();
  form.append('title', 'T');
  form.append('file', new File(['content'], 'a.txt', { type: 'text/plain' }));
  const fromForm = await echo(await request.post('/api/echo', { multipart: form }));
  for (const { type, body } of [fromObject, fromForm]) {
    expect(type).toBe('multipart/form-data');
    for (const part of ['name="title"', 'T', 'name="file"', 'filename="a.txt"', 'text/plain', 'content']) expect(body).toContain(part);
  }
});

test('adds query parameters', async ({ request }) => {
  expect((await echo(await request.get('/api/echo?z=0', { params: { a: 'x y', b: 2, c: true } }))).query).toBe('?z=0&a=x+y&b=2&c=true');
  expect((await echo(await request.get('/api/echo', { params: 'q=1&q=2' }))).query).toBe('?q=1&q=2');
  expect((await echo(await request.get('/api/echo', { params: new URLSearchParams({ q: '3' }) }))).query).toBe('?q=3');
});

test('reads an answer', async ({ request }) => {
  const zipped = await request.get('/api/zipped');
  expect(await zipped.text()).toBe('unzipped');
  expect(await zipped.body()).toEqual(Buffer.from('unzipped'));
  expect(zipped.url()).toBe('http://127.0.0.1:4197/api/zipped');
  const login = await request.post('/api/login');
  expect([login.status(), login.statusText(), login.ok()]).toEqual([204, 'No Content', true]);
  expect(login.headers()['set-cookie'].split('\n')).toHaveLength(3);
  const broken = await request.get('/api/broken');
  expect(broken.ok()).toBe(false);
  await expect(broken).not.toBeOK();
});

test('keeps cookies', async ({ request }) => {
  await request.post('/api/login');
  expect((await echo(await request.get('/api/echo'))).cookie).toBe('token=secret; old=1');
  await request.post('/api/logout');
  expect((await echo(await request.get('/api/echo'))).cookie).toBe('old=1');
  expect((await request.storageState()).cookies.map(({ name }) => name).sort()).toEqual(['deep', 'old']);
});

test('shares cookies with the page', async ({ page, request }) => {
  await page.request.post('/api/login');
  await page.goto('/cookie');
  await expect(page.locator('#seen')).toHaveText('old=1');
  expect((await echo(await page.request.get('/api/echo'))).cookie.split('; ').sort()).toEqual(['old=1', 'token=secret', 'visited=yes']);
  expect((await echo(await page.context().request.get('/api/echo'))).cookie).toContain('visited=yes');
  await page.request.post('/api/logout');
  expect((await echo(await page.request.get('/api/echo'))).cookie).not.toContain('token');
  expect((await echo(await request.get('/api/echo'))).cookie).toBeNull();
});

test('follows redirects', async ({ request }) => {
  for (const [status, method, body] of [[301, 'GET', ''], [302, 'GET', ''], [303, 'GET', ''], [307, 'POST', 'x'], [308, 'POST', 'x']] as const) {
    const response = await request.post(`/api/moved?status=${status}`, { data: 'x' });
    expect(response.url()).toMatch(/echo$/);
    expect(await echo(response)).toMatchObject({ method, body });
  }
  expect((await request.get('/api/moved?status=302', { maxRedirects: 0 })).status()).toBe(302);
  await expect(request.get('/api/loop', { maxRedirects: 3 })).rejects.toThrow();
});

test('sends again what was cut off', async ({ request }) => {
  const to = (times: number) => `/api/cut?times=${times}&name=${times}-${test.info().testId}-${test.info().retry}`;
  expect(await echo(await request.post(to(2), { data: 'x', maxRetries: 2 }))).toMatchObject({ method: 'POST', body: 'x' });
  await expect(request.post(to(3), { data: 'x', maxRetries: 2 })).rejects.toThrow();
  await expect(request.post(to(1), { data: 'x' })).rejects.toThrow();
  // on a connection that an answer came over
  expect(await echo(await request.post(to(0), { data: 'x' }))).toMatchObject({ body: 'x' });
  await expect(request.post(to(4), { data: 'x' })).rejects.toThrow();
});

test('logs in when asked to', async ({ playwright }) => {
  const context = await playwright.request.newContext({ httpCredentials: { username: 'ada', password: 'pw' } });
  expect(await (await context.get('/api/private')).text()).toBe('Basic YWRhOnB3');
  await context.dispose();
  await expect(context.get('/api/private')).rejects.toThrow();
});

test.describe('with options', () => {
  test.use({ extraHTTPHeaders: { 'X-Extra': 'yes' } });
  test('sends extra headers', async ({ request, playwright }) => {
    expect((await echo(await request.get('/api/echo'))).extra).toBe('yes');
    expect((await echo(await request.get('/api/echo', { headers: { 'x-extra': 'mine' } }))).extra).toBe('mine');
    expect((await echo(await (await playwright.request.newContext()).get('/api/echo'))).extra).toBe('yes');
    expect((await echo(await (await api.newContext()).get('/api/echo'))).extra).toBe('yes');
  });
});

test.describe('in hooks', () => {
  let method = '';
  test.beforeAll(async ({ request }) => {
    method = (await echo(await request.get('/api/echo'))).method;
  });
  test('works in beforeAll', () => expect(method).toBe('GET'));
});
test.describe('page in hooks', () => {
  test.beforeAll(async ({ page }) => {
    await page.goto('/');
  });
  test('fails: page in beforeAll', () => {});
});

test('fails: toBeOK', async ({ request }) => { await expect(await request.get('/api/broken')).toBeOK(); });
test('fails: failOnStatusCode', async ({ request }) => { await request.get('/api/broken', { failOnStatusCode: true }); });
test('fails: no server', async ({ request }) => { await request.get('http://127.0.0.1:9/'); });
test('fails: too slow', async ({ request }) => { await request.get('/api/slow', { timeout: 100 }); });
