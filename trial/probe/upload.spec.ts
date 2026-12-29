import { test, type BrowserContext, type Page } from '@playwright/test';

const server = 'https://sync.example.test';
const answers: Record<string, unknown> = {
  '/account/needs-bootstrap': { status: 'ok', data: { bootstrapped: true, multiuser: false, availableLoginMethods: [{ method: 'password', active: true, displayName: 'password' }] } },
  '/account/login-methods': { methods: [{ method: 'password', active: true }] },
  '/account/validate': { status: 'ok', data: { validated: true, userName: 'a', displayName: 'A', userId: 'u', permission: 'ADMIN', loginMethod: 'password' } },
  '/sync/list-user-files': { status: 'ok', data: [] },
  '/sync/upload-user-file': { status: 'ok', groupId: 'g' },
};
for (const serviceWorkers of ['allow', 'block'] as const) {
  test(`uploads with service workers: ${serviceWorkers}`, async ({ browser }) => {
    const context: BrowserContext = await browser.newContext({ serviceWorkers, viewport: { width: 1280, height: 1300 } });
    const page: Page = await context.newPage();
    const start = Date.now();
    const say = (what: string) => console.log(`PROBE ${serviceWorkers} ${Date.now() - start} ${what}`.slice(0, 600));
    page.on('console', (message) => say(`console ${message.type()} ${message.text()}`));
    page.on('pageerror', (error) => say(`error ${error.message}`));
    page.on('request', (request) => request.url().startsWith(server) && say(`request ${request.method()} ${request.url()}`));
    page.on('requestfailed', (request) => say(`failed ${request.method()} ${request.url()} ${request.failure()?.errorText}`));
    await context.route(`${server}/**`, async (route) => {
      const request = route.request();
      const path = new URL(request.url()).pathname;
      try {
        say(`route ${request.method()} ${path} ${JSON.stringify(request.headers()).slice(0, 300)}`);
        if (path === '/sync/sync') await route.fulfill({ status: 503, json: { status: 'error', reason: 'network-failure' } });
        else await route.fulfill({ json: answers[path] ?? { status: 'ok', data: {} } });
        say(`answered ${path}`);
      } catch (error) {
        say(`route broke ${path} ${error}`);
      }
    });
    await page.goto('/');
    await page.getByRole('button', { name: 'Start budgeting' }).waitFor();
    await page.evaluate(async (url) => {
      await (window as any).$send('set-server-url', { url, validate: false });
      await (window as any).$send('subscribe-set-token', { token: 'test-session' });
    }, server);
    await page.reload();
    await page.getByRole('button', { name: 'Start budgeting' }).click();
    await page.getByRole('heading', { name: 'New budget' }).waitFor();
    await page.waitForTimeout(1000);
    say(`state ${JSON.stringify(await page.evaluate(() => ({ controlled: !!navigator.serviceWorker?.controller, isolated: crossOriginIsolated })))}`);
    await page.getByRole('button', { name: 'Create budget' }).click();
    for (let i = 0; i < 16 && !(await page.getByTestId('budget-table').isVisible()); i++) await page.waitForTimeout(500);
    say(`table ${await page.getByTestId('budget-table').isVisible()}`);
    await context.close();
  });
}
