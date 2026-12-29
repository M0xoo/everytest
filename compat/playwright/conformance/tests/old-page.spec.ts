import { test, expect, type Page } from '@playwright/test';

// A router changes the address first and shows the new page a moment later. What a test does after it saw the address
// is meant for the new page, also when the old one has something that fits.
type Case = { before: string; after: string; act: (page: Page) => Promise<unknown>; left: string; is: unknown };

const cases: Record<string, Case> = {
  setInputFiles: {
    before: '<button>Save changes</button>', after: '<label>Change <input type="file"></label>',
    act: (page) =>
      page.getByRole('button', { name: /change/i }).setInputFiles({ name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('a') }),
    left: 'document.querySelector("input")?.files[0]?.name', is: 'a.txt',
  },
  click: {
    before: '<button>Save changes</button>', after: '<button onclick="this.title = \'clicked\'">Change</button>',
    act: (page) => page.getByRole('button', { name: /change/i }).click(),
    left: 'document.querySelector("button")?.title', is: 'clicked',
  },
  fill: {
    before: '<input aria-label="Name">', after: '<input aria-label="New name">',
    act: (page) => page.getByLabel(/name/i).fill('Ada'),
    left: 'document.querySelector("input")?.value', is: 'Ada',
  },
};

for (const [name, { before, after, act, left, is }] of Object.entries(cases)) {
  for (const delay of [5, 35]) {
    test(`${name} waits for the page of a new address, ${delay} ms`, async ({ page }) => {
      await page.goto('/');
      await page.evaluate(({ before, after, delay }) => {
        document.body.innerHTML = before;
        setTimeout(() => {
          history.pushState(null, '', '/next');
          document.body.dataset.state = 'loading';
          setTimeout(() => (document.body.innerHTML = after), delay);
        }, 120);
      }, { before, after, delay });
      await expect(page).toHaveURL(/\/next$/);
      await act(page);
      await page.waitForTimeout(100);
      expect(await page.evaluate(left)).toBe(is);
    });
  }
}
