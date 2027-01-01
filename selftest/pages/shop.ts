// The pages of the server under test, with a stand-in for what they ask it.
import { join } from 'node:path';
import { test as base, ended, expect, started } from '../server/team';

export { expect };

export interface Pages {
  address: string;
  /** Opens a page as somebody who is signed in. */
  open(path: string): Promise<void>;
  /** Makes the run that goes on do something: `break` the connection, give only `short` answers, or `end`. Answers how many listen to it. */
  live(does: string): Promise<number>;
}

export const test = base.extend<{ pages: Pages }, { address: string }>({
  address: [
    async ({ server }, use) => {
      const standIn = await started(['node', join(__dirname, 'stand-in.mjs')], server.folder, { EVERYTEST_SERVER: server.address });
      await use(standIn.address);
      await ended(standIn.process);
    },
    { scope: 'worker' },
  ],
  pages: async ({ address, page }, use) => {
    const problems: string[] = [];
    page.on('pageerror', error => problems.push(error.message));
    // Also what the page is not allowed to load is said there.
    page.on('console', message => {
      if (message.type() === 'error' && !/ERR_|status of 40/.test(message.text())) problems.push(message.text());
    });
    await use({
      address,
      async open(path) {
        await page.goto(`${address}/v1/sign-in/github?page=${encodeURIComponent(path)}`);
      },
      live: does => page.evaluate(async does => (await (await fetch(`/stand-in/runs/r_215/${does}`)).json()).listens, does),
    });
    expect(problems).toEqual([]);
  },
});
