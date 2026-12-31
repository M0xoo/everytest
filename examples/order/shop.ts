import { test as base, expect } from 'everytest';

/** Every test has a shop of its own, with its own database, broker and mail server. */
export const test = base.extend({
  baseURL: async ({ terminal, database, kafka, mail }, use) => {
    const env = { DATABASE_URL: await database.address(), KAFKA: await kafka.address(), MAIL: await mail.address() };
    await terminal.run('node server.mjs', { env });
    await expect(terminal.getByText('http://')).toBeVisible();
    await use((await terminal.output()).match(/http:\/\/\S+/)![0]);
  },
});
export { expect };
