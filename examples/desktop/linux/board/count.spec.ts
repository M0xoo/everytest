import { test, expect } from 'everytest';

// Every one is out of sight at first, and chosen from further down or up than the last.
for (let time = 0; time < 40; time++) {
  const topic = 9 + ((time * 7) % 32);
  test(`reads ${time}`, async ({ desktop }) => {
    await desktop.getByText(`Topic ${topic}`, { exact: true }).click();
    await expect(desktop.getByText(/^Reading topic/)).toHaveText(`Reading topic ${topic}`, { timeout: 2_000 });
    await desktop.getByText(`Topic ${topic > 24 ? 2 : 39}`, { exact: true }).click();
    await expect(desktop.getByText(/^Reading topic/)).toHaveText(`Reading topic ${topic > 24 ? 2 : 39}`, { timeout: 2_000 });
  });
}
