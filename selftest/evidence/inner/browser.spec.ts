import { test, expect } from 'everytest';

const page = (text: string) => `<body style="background: linear-gradient(gold, teal)"><h1>${text}</h1>`;

test('passes', async ({ page: tab }) => {
  await tab.setContent(page('Fine'));
  await expect(tab.getByText('Fine')).toBeVisible();
  // The last thing it does has to be in its video.
  await tab.evaluate(() => (document.body.style.background = 'red'));
});

test('fails', async ({ page: tab }) => {
  await tab.setContent(page('Broken'));
  await expect(tab.getByText('Fine')).toBeVisible();
});
