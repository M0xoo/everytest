// E-mail: a server for each test, and one at a port that all share.
import { expect, test } from '../project';
import { checkWithout, provesMatchers } from './outside';

const PORT = 18025;
const config = (options = '') => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 20_000, use: { mailOptions: { ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ mail, terminal }) => {
  const to = process.env.SHARED ? 'ada' + i + '@example.com' : 'ada@example.com';
  await expect(mail.to(to)).toBeEmpty();
  const env = { MAIL: await mail.address(), TO: to };
  await terminal.exec(['sh', '-c', \`printf 'Subject: number \${i}\\\\n\\\\nhello\\\\n' | curl -sS "$MAIL" --mail-from shop@example.com --mail-rcpt "$TO" --upload-file -\`], { env });
  await expect(mail.to(to)).toHaveMessages([{ subject: 'number ' + i, text: 'hello' }]);
});
`;

test.beforeEach(({ project }) => project.write({ 'everytest.config.ts': config() }));

test('gives every test a server of its own', async ({ project }) => {
  project.write({ 'a.spec.ts': ALONE });
  expect((await project.check()).said).toContain('24 passed');
});

test('shares one at a port', async ({ project }) => {
  project.write({ 'everytest.config.ts': config(`port: ${PORT}`), 'a.spec.ts': ALONE });
  project.env.SHARED = '1';
  expect((await project.check()).said).toContain('24 passed');
});

test('sees at once what an app sends', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test, expect } from 'everytest';
test('waits', async ({ mail, terminal }) => {
  const env = { MAIL: await mail.address() };
  let waited = 0;
  for (let i = 0; i < 8; i++) {
    const write = terminal.exec(['sh', '-c', \`sleep 0.1; printf 'Subject: \${i}\\\\n\\\\nx\\\\n' | curl -sS "$MAIL" --mail-from a@example.com --mail-rcpt b@example.com --upload-file -; perl -MTime::HiRes=time -e 'print int(time * 1000)'\`], { env });
    await expect(mail.to()).toContainMessage({ subject: String(i) });
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim());
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(400);
});
`,
  });
  expect((await project.check()).said).toContain('1 passed');
});

/** A mail as a program of Python sends it, which signs in, and what it says must be in it. */
const PYTHON = `import os, smtplib
from email.message import EmailMessage
mail = EmailMessage()
mail['From'] = 'Shop <shop@example.com>'
mail['To'] = 'Ada <ada@example.com>'
mail['Cc'] = 'bob@example.com'
mail['Bcc'] = 'eve@example.com'
mail['Subject'] = 'Willkommen, Zoë ☺'
mail.set_content('Grüße\\n.a line with a dot\\n' + 'long ' * 300 + '\\nhttps://example.com/text\\n')
mail.add_alternative('<p>Grüße</p><a class="x" href="https://example.com/in?user=zoë&amp;code=42">Go</a><a href="https://example.com/out">Leave</a>', subtype='html')
mail.add_attachment(b'x' * 1234, maintype='application', subtype='pdf', filename='bill.pdf')
host, port = os.environ['MAIL'].removeprefix('smtp://').split(':')
with smtplib.SMTP(host, int(port)) as server:
    server.login('owner', 'not-to-be-seen')
    server.send_message(mail)
    server.send_message(mail)
`;

const READS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('reads', async ({ mail, terminal }) => {
  const sent = terminal.exec(['python3', 'send.py'], { env: { MAIL: await mail.address() } });
  const link = await mail.to('eve@example.com').link('code=');
  expect((await sent).exitCode).toBe(0);
  await expect(mail.to('BOB@example.com')).toHaveCount(2);
  await expect(mail.to()).toHaveMessages([{ subject: /^Willkommen/ }, { subject: /Zoë ☺$/ }]);
  await expect(mail.to('nobody@example.com')).toBeEmpty();
  writeFileSync('seen.json', JSON.stringify({ link: link ?? null, last: await mail.to().link(/out$/) ?? null, mail: (await mail.to().messages())[0] }));
});
`;

test('reads what another program sent', async ({ project }) => {
  project.write({ 'send.py': PYTHON, 'a.spec.ts': READS });
  expect((await project.check()).said).toContain('1 passed');
  const { link, last, mail } = JSON.parse(project.read('seen.json'));
  expect({ link, last }).toEqual({ link: 'https://example.com/in?user=zoë&code=42', last: 'https://example.com/out' });
  expect(mail).toMatchObject({
    from: 'shop@example.com',
    to: 'ada@example.com, eve@example.com, bob@example.com',
    subject: 'Willkommen, Zoë ☺',
    links: ['https://example.com/in?user=zoë&code=42', 'https://example.com/out'],
    attachments: [{ name: 'bill.pdf', size: 1234 }],
  });
  expect(mail.text.replace(/\r/g, '')).toBe('Grüße\n.a line with a dot\n' + 'long '.repeat(300) + '\nhttps://example.com/text');
  expect(mail.html).toContain('<p>Grüße</p>');
  expect((await checkWithout(project, 'everytest-mail', 'link')).said).toContain('1 passed');
  expect(JSON.parse(project.read('seen.json')).link).toBe(null);
});

test('says what came instead, and no password', async ({ project }) => {
  project.write({
    'send.py': PYTHON,
    'a.spec.ts': `import { test, expect } from 'everytest';
test('subject', async ({ mail, terminal }) => {
  await terminal.exec(['python3', 'send.py'], { env: { MAIL: await mail.address() } });
  await expect(mail.to('ada@example.com')).toContainMessage({ subject: 'Goodbye' }, { timeout: 100 });
});
test('link', async ({ mail }) => { await mail.to().link({ timeout: 100 }); });
`,
  });
  const { said } = await project.check();
  expect(said).toContain('2 failed');
  expect(said).toContain('"subject":"Willkommen, Zoë ☺"');
  expect(said).toContain('there is no such link');
  expect(said).not.toContain('<p>');
  expect(said).not.toContain('not-to-be-seen');
});

test('says when the port is taken', async ({ project, terminal }) => {
  await terminal.run(['python3', '-m', 'http.server', String(PORT + 1), '--bind', '127.0.0.1']);
  await expect.poll(async () => (await project.run(['curl', '-s', `http://127.0.0.1:${PORT + 1}`])).exitCode, { timeout: 10_000 }).toBe(0);
  project.write({ 'everytest.config.ts': config(`port: ${PORT + 1}`), 'a.spec.ts': "import { test } from 'everytest';\ntest('opens', async ({ mail }) => { await mail.address(); });\n" });
  expect((await project.check()).said).toContain(`cannot listen at port ${PORT + 1}`);
});

test('fails what is not so', async ({ project }) => {
  await provesMatchers(project, 'everytest-mail', 'mail, terminal', `for (const subject of ['one', 'two'])
    await terminal.exec(['sh', '-c', \`printf 'Subject: \${subject}\\\\n\\\\nhello\\\\n' | curl -sS "$MAIL" --mail-from a@example.com --mail-rcpt b@example.com --upload-file -\`], { env: { MAIL: await mail.address() } });`, [
    "expect(mail.to()).toHaveCount(1, SOON)",
    "expect(mail.to('ada@example.com')).toHaveCount(2, SOON)",
    "expect(mail.to('b@example.com')).not.toHaveCount(2, SOON)",
    "expect(mail.to()).toBeEmpty(SOON)",
    "expect(mail.to('ada@example.com')).not.toBeEmpty(SOON)",
    "expect(mail.to()).toHaveMessages([{ subject: 'one' }], SOON)",
    "expect(mail.to()).toHaveMessages([{ subject: 'two' }, { subject: 'one' }], SOON)",
    "expect(mail.to()).not.toHaveMessages([{ subject: 'one' }, { subject: 'two' }], SOON)",
    "expect(mail.to()).toContainMessage({ subject: 'one', text: 'bye' }, SOON)",
    "expect(mail.to()).not.toContainMessage({ subject: 'two' }, SOON)",
  ]);
});
