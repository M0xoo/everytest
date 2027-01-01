import { test, expect } from 'everytest';

test('begins empty', async ({ mail }) => {
  await expect(mail.to()).toBeEmpty();
});

test('waits for the mail of a program', async ({ mail, terminal }) => {
  const env = { MAIL: await mail.address() };
  await terminal.run('sleep 0.3; curl -s "$MAIL" --mail-from shop@example.com --mail-rcpt ada@example.com --upload-file welcome.txt', { env });
  await expect(mail.to('ada@example.com')).toContainMessage({ subject: 'Welcome', text: /Hello Ada/ });
  expect(await mail.to('ada@example.com').link(/confirm/)).toBe('https://example.com/confirm?user=ada&code=42');
  await expect(mail.to('bob@example.com')).toBeEmpty();
  await expect(terminal).toHaveExitCode(0);
});
