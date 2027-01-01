// What an editor must understand, and what it must reject. Only type-checked, never run.
import { defineConfig, devices, expect, test, type Locator } from 'everytest';

declare module 'everytest' {
  interface Plugins {
    post: { inbox(address: string): Promise<{ subject: string }[]> };
  }
}

test.use({ viewport: { width: 400, height: 700 }, terminalOptions: { columns: 100, env: { TERM: null } } });

test('a page', async ({ page, request }) => {
  await page.goto('/');
  const name: Locator = page.getByLabel('Name');
  await expect(name).toHaveValue('Ada', { timeout: 100 });
  await expect(name).not.toBeVisible();
  await expect.poll(() => 1).toBe(1);
  await expect.soft(name).toBeVisible();
  expect((await request.get('/')).ok()).toBe(true);
  expect([1, 2]).toHaveLength(2);
  const anything: any = 1;
  expect(anything).toBe(1);
  // @ts-expect-error a page has no such thing
  await page.submit('Ada');
});

test('a terminal', async ({ terminal }) => {
  await terminal.run(['echo', 'Ada'], { cwd: '/' });
  await expect(terminal.getByText(/ada/i).first()).toHaveStyle({ color: 'green', bold: true });
  await expect(terminal).toHaveExitCode(0);
  await expect.soft(terminal.row(-1)).not.toContainText('error');
  const code: number = await terminal.waitForExit();
  expect(code).toBe(0);
  // @ts-expect-error a terminal does not end with a text
  await expect(terminal).toHaveExitCode('0');
});

test('phones', async ({ android, ios }) => {
  await android.getByRole('textbox', { name: 'Address' }).fill('me@studio');
  await expect(android.getByText('Saved')).toBeVisible();
  await android.addMedia(['cat.png']);
  expect(await android.likeness({ path: 'home.png' })).toBeGreaterThan(99);
  await ios.launch({ clear: true });
  await expect(ios.getByRole('switch')).toBeChecked();
});

test('an app of the desktop', async ({ desktop }) => {
  await desktop.menu('File', 'New');
  await desktop.setClipboard(await desktop.clipboard());
  await desktop.getByRole('row').first().openMenu();
  await expect(desktop.getByText('Delete')).toBeVisible();
  // @ts-expect-error only the app has a menu bar
  await desktop.getByText('Delete').menu('File');
});

test('a database', async ({ database }) => {
  await database.insert('customers', [{ name: 'Ada' }]);
  await expect(database.table('customers', { name: 'Ada' })).toHaveCount(1);
  await expect(database.query('SELECT name FROM customers WHERE id = ?', 1)).toHaveValue(/ada/i);
  const count: number = await database.table('customers').count();
  expect(count).toBe(1);
  const address: string = await database.address();
  expect(address).toContain('postgres:');
  // @ts-expect-error rows are not to be seen
  await expect(database.table('customers')).toBeVisible();
});

test('servers an app talks to', async ({ redis, mongodb, rabbitmq, kafka, mail, s3, page }) => {
  await redis.set('cart:1', { items: 2 });
  await expect(redis.key('cart:1')).toContain({ items: '2' });
  await expect(redis.keys('cart:*')).toHaveCount(1, { timeout: 100 });
  await mongodb.insert('customers', { name: 'Ada' });
  await expect(mongodb.find('customers', { name: 'Ada' })).toContainDocument({ name: 'Ada' });
  await rabbitmq.publish({ exchange: 'orders', key: 'paid' }, { id: 1 });
  await expect(rabbitmq.published('orders', 'paid')).toHaveMessages([{ id: 1 }]);
  await kafka.send('orders', 'paid', { key: 'ada' });
  await expect(kafka.topic('orders', 'ada')).not.toBeEmpty();
  await page.goto(await mail.to('ada@example.com').link(/confirm/));
  const [{ subject }] = await mail.to().messages();
  expect(subject).toBe('Welcome');
  await s3.putFile('a.html', 'a.html', { type: 'text/html' });
  await expect(s3.object('a.html')).toExist();
  await expect(s3.objects()).toHaveCount(1);
  // @ts-expect-error there is no message at a key
  await expect(redis.key('cart:1')).toContainMessage('paid');
  // @ts-expect-error a mail server has no image
  test.use({ mailOptions: { server: 'mail:1' }, s3Options: { url: 'http://localhost' } });
});

test('a plugin of our own', async ({ post }) => {
  expect(await post.inbox('ada@studio')).toEqual([{ subject: 'Welcome' }]);
});

const signedIn = test.extend<{ user: string }>({
  user: async ({ terminal }, use) => use(await terminal.text()),
});
signedIn('a fixture', async ({ user, page }) => {
  await page.getByText(user).click();
});

export default defineConfig({
  testDir: 'tests',
  use: {
    baseURL: 'http://localhost',
    androidOptions: { app: 'app.apk', devices: 3 },
    iosOptions: { device: 'iPad mini' },
    databaseOptions: { server: 'postgres:18' },
  },
  projects: [{ name: 'phone', use: { ...devices['iPhone 15'] } }],
});
