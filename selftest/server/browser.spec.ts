// A browser that signs in to the pages of the server, and what others can make it do.
import { expect, next, serve, test } from './team';

/** Signs in to a page, and answers where the browser goes at the end. Each `browser` keeps its cookies. */
async function signIn(browser: any, address: string, page: string, person: string) {
  const service = await next(browser, `${address}/v1/sign-in/stand-in?page=${encodeURIComponent(page)}`);
  return browser.get(await next(browser, service, person), { maxRedirects: 0 });
}

test('goes to the page it came for, with a cookie that no script can read', async ({ server, playwright }) => {
  const browser = await playwright.request.newContext();
  expect(await (await browser.get(`${server.address}/v1`)).json()).toMatchObject({ signIn: [{ id: 'stand-in', name: 'The stand-in' }] });
  expect((await browser.get(`${server.address}/v1/me`)).status()).toBe(401);
  const back = await signIn(browser, server.address, '/acme?tab=runs', 'ada');
  expect(back.headers().location).toBe(`${server.address}/acme?tab=runs`);
  expect(back.headers()['set-cookie']).toMatch(/^session=everytest_session_\S+; Path=\/; Max-Age=\d+; HttpOnly; SameSite=Lax$/);
  expect(await (await browser.get(`${server.address}/v1/me`)).json()).toMatchObject({ name: 'ada' });
});

test('goes to no page of somebody else', async ({ server, playwright }) => {
  const browser = await playwright.request.newContext();
  for (const page of ['https://evil.example/', '//evil.example/', '/\\evil.example/', '/\t/evil.example/', 'evil', 'javascript:alert(1)']) {
    const back = await signIn(browser, server.address, page, 'ada');
    expect(back.headers().location, page).toBe(`${server.address}/`);
  }
});

test('a link that somebody else began signs nobody in', async ({ server, playwright }) => {
  const mallory = await playwright.request.newContext();
  const service = await next(mallory, `${server.address}/v1/sign-in/stand-in?page=/`);
  const link = await next(mallory, service, 'mallory');
  const ada = await playwright.request.newContext();
  // Also not when she is at the service herself.
  await next(ada, `${server.address}/v1/sign-in/stand-in?page=/`);
  expect((await ada.get(link, { maxRedirects: 0 })).status()).toBe(400);
  expect((await ada.get(`${server.address}/v1/me`)).status()).toBe(401);
  // It was the browser and not the link: it still works in the one that began it.
  expect((await mallory.get(link, { maxRedirects: 0 })).status()).toBe(302);
});

test('says why nobody is signed in', async ({ server, playwright }) => {
  const browser = await playwright.request.newContext();
  const back = await signIn(browser, server.address, '/acme', '');
  expect(back.headers().location).toBe(`${server.address}/sign-in?error=Nobody+agreed+to+this`);
  expect((await browser.get(`${server.address}/v1/me`)).status()).toBe(401);
});

test('a page of somebody else cannot act with the cookie', async ({ server, playwright }) => {
  const browser = await playwright.request.newContext();
  const back = await signIn(browser, server.address, '/', 'joan');
  const token = back.headers()['set-cookie'].match(/^session=([^;]+)/)![1];
  const signOut = async (headers: Record<string, string>) => (await browser.delete(`${server.address}/v1/tokens`, { headers })).status();
  expect(await signOut({})).toBe(403);
  expect(await signOut({ origin: 'https://evil.example' })).toBe(403);
  expect(await signOut({ origin: 'null' })).toBe(403);
  expect((await browser.get(`${server.address}/v1/me`)).status()).toBe(200);
  expect(await signOut({ origin: server.address })).toBe(200);
  expect((await browser.get(`${server.address}/v1/me`)).status()).toBe(401);
  // Not only the browser forgot it.
  const other = await playwright.request.newContext();
  expect((await other.get(`${server.address}/v1/me`, { headers: { authorization: `Bearer ${token}` } })).status()).toBe(401);
});

test('at a public address another server of the same domain cannot put its cookie in place of ours', async ({ playwright }) => {
  // One that knows its public address, asked where it listens.
  const server = await serve('server', 'address: https://tests.acme.com');
  try {
    const ask = async (url: string, headers: Record<string, string> = {}) => {
      const browser = await playwright.request.newContext();
      return browser.get(url.replace('https://tests.acme.com', server.address), { maxRedirects: 0, headers });
    };
    const signIn = async (named: string) => {
      const left = await ask('https://tests.acme.com/v1/sign-in/stand-in?page=/');
      const cookie = left.headers()['set-cookie'];
      const back = await ask(left.headers().location, { 'x-person': 'ada' });
      return { cookie, back: await ask(back.headers().location, { cookie: `${named}=${cookie.match(/=([^;]+)/)![1]}` }) };
    };
    const { cookie, back } = await signIn('__Host-signing-in');
    // Browsers take a cookie of this name only like this, and from this very server.
    expect(cookie).toMatch(/^__Host-signing-in=\S+; Path=\/; Max-Age=\d+; HttpOnly; SameSite=Lax; Secure$/);
    const session = back.headers()['set-cookie'];
    expect(session).toMatch(/^__Host-session=everytest_session_\S+; Path=\/; Max-Age=\d+; HttpOnly; SameSite=Lax; Secure$/);
    expect((await signIn('signing-in')).back.status()).toBe(400);
    const token = session.match(/=([^;]+)/)![1];
    expect((await ask('https://tests.acme.com/v1/me', { cookie: `session=${token}` })).status()).toBe(401);
    expect((await ask('https://tests.acme.com/v1/me', { cookie: `session=other; __Host-session=${token}` })).status()).toBe(200);
  } finally {
    await server.end();
  }
});
