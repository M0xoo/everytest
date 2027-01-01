import { test, expect } from 'everytest';

// Two apps at once, and neither sees the text or the clipboard of the other.
for (const mine of ['one', 'two']) {
  test(`keeps ${mine} to itself`, async ({ desktop }) => {
    const title = desktop.getByPlaceholder('Title');
    await expect(title).toHaveValue('');
    expect(await desktop.clipboard()).toBe('');
    for (let round = 0; round < 5; round++) {
      await title.fill(`${mine} ${round}`);
      await title.press('Control+a');
      await desktop.press('Control+c');
      await expect.poll(() => desktop.clipboard()).toBe(`${mine} ${round}`);
      await title.press('End');
      await desktop.press('Control+v');
      await expect(title).toHaveValue(`${mine} ${round}${mine} ${round}`);
    }
  });
}
