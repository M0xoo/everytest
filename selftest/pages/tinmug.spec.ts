// Pictures of the pages for the site: a made-up team with real runs on the real server. Nobody in it exists.
// They are in .everytest/pictures/site under the names that the site uses, as large as the window and with two pixels for each.
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { freePort, Project } from '../project';
import { looksGood, SCHEMES } from './looks';
import { expect, test as base, title } from './people';

const everytest = process.env.EVERYTEST_UNDER_TEST!;

const test = base.extend<{ folder: (files?: string) => Project }>({
  folder: async ({ terminal }, use) => {
    const projects: Project[] = [];
    await use(files => {
      const project = new Project(terminal);
      projects.push(project);
      if (files) project.copy(files);
      for (const name of ['GITHUB_ACTIONS', 'GITLAB_CI', 'CLAUDECODE', 'CURSOR_AGENT', 'GEMINI_CLI', 'GITHUB_ACTOR']) project.env[name] = null;
      return project;
    });
    for (const project of projects) {
      await project.run([everytest, 'stop', '--all']);
      rmSync(project.directory, { recursive: true, force: true });
    }
  },
});

/** Asks the server as whoever is at the page. */
const ask = (page, method: string, path: string, data?: object) =>
  page.evaluate(async ([method, path, body]) => {
    const answer = await fetch(`/v1${path}`, { method, body });
    if (!answer.ok) throw new Error(`${method} ${path}: ${await answer.text()}`);
    return answer.json();
  }, [method, path, data && JSON.stringify(data)]);

const git = async (project: Project, ...given: string[]) => {
  const { exitCode, said } = await project.run(['git', '-c', 'user.name=Ada', '-c', 'user.email=ada@example.com', ...given]);
  expect(exitCode, said).toBe(0);
};

/** What people read where they sign in. A picture should not show the name that the other tests use. */
async function callSignIn(server, from: string, to: string) {
  const config = join(server.folder, 'server.yml');
  await server.stop();
  writeFileSync(config, readFileSync(config, 'utf8').replace(`title: ${from}\n`, `title: ${to}\n`));
  await server.start();
}
test.beforeEach(({ server }) => callSignIn(server, 'The stand-in', 'GitHub'));
test.afterEach(({ server }) => callSignIn(server, 'GitHub', 'The stand-in'));

test('pictures of a team that has something to fix', async ({ visit, server, folder }) => {
  test.setTimeout(240_000);
  const ada = await visit('Ada', '/ada/keys');
  let bob = ada;
  await ask(ada, 'POST', '/accounts', { id: 'tinmug', name: 'Tinmug' });
  for (const [who, role] of [['Bob', 'member'], ['Cleo', 'viewer']]) {
    const { link } = await ask(ada, 'POST', '/accounts/tinmug/invitations', { who, how: 'stand-in', role });
    const guest = await visit(who, new URL(link).pathname);
    await guest.getByRole('button', { name: `Join as ${who}` }).click();
    await expect(title(guest)).toContainText('people');
    if (who === 'Bob') bob = guest;
  }
  await ask(ada, 'POST', '/accounts/tinmug/invitations', { who: 'dan', how: 'stand-in', role: 'member' });
  const keys: Record<string, string> = {};
  for (const [project, name, maker] of [['tinmug', 'nightly-agent', bob], ['tinmug-cli', 'release-check', bob], ['tinmug-api', 'fix-agent', ada]] as const) {
    await ask(ada, 'POST', '/accounts/tinmug/projects', { id: project });
    keys[project] = (await ask(maker, 'POST', '/accounts/tinmug/keys', { name, project })).key;
  }

  const send = async (project: Project, id: string, person: string, passes: boolean) => {
    const env = { EVERYTEST_SERVER: server.address, EVERYTEST_KEY: keys[id], USER: person, PORT: String(await freePort()) };
    const { exitCode, stderr, said } = await project.run([everytest, 'check', '--no-session', '--continue', 'never'], env);
    expect(exitCode, said).toBe(passes ? 0 : 1);
    const run = /This run: (\S+)/.exec(stderr)?.[1];
    expect(run, said).toBeTruthy();
    return new URL(run!).pathname;
  };

  const shop = folder(join(__dirname, 'tinmug'));
  shop.write({ 'words.txt': 'Place order\n' });
  await git(shop, 'init', '-q', '-b', 'main');
  await git(shop, 'add', '.');
  await git(shop, 'commit', '-q', '-m', 'A shop for mugs');
  await send(shop, 'tinmug', 'Bob', true);

  const command = folder();
  const prints = (delivery: string, total: string) => ({ 'tinmug.sh': `echo 'Enamel mug, green   4 x $14'\necho 'Delivery ${delivery}'\necho 'Total               ${total}'\n` });
  command.write({
    ...prints('free', '$56.00'),
    'order.spec.ts': `import { expect, test } from 'everytest';
test('has free delivery from $50', async ({ terminal }) => {
  await terminal.run('sh tinmug.sh order --mugs 4');
  await expect(terminal.getByText('Total')).toBeVisible();
  await expect(terminal.getByText('Delivery free')).toBeVisible({ timeout: 500 });
});
test('ends without an error', async ({ terminal }) => {
  await terminal.run('sh tinmug.sh order --mugs 4');
  await expect(terminal).toHaveExitCode(0);
});
`,
  });
  await git(command, 'init', '-q', '-b', 'main');
  for (const [person, words] of [['Bob', 'Order from a terminal'], ['Ada', 'Show what mugs cost'], ['Bob', 'Print the total last']]) {
    command.write({ 'words.txt': words });
    await git(command, 'add', '.');
    await git(command, 'commit', '-q', '-m', words);
    await send(command, 'tinmug-cli', person, true);
  }

  shop.write({ 'readme.md': 'Mugs, and where to buy them\n' });
  await git(shop, 'add', '.');
  await git(shop, 'commit', '-q', '-m', 'Tell people what this is');
  await send(shop, 'tinmug', 'Ada', true);

  await git(command, 'checkout', '-q', '-b', 'delivery');
  command.write(prints('           $4.00', '$60.00'));
  await git(command, 'commit', '-q', '-a', '-m', 'Take $4 for delivery');
  await send(command, 'tinmug-cli', 'Bob', false);

  await git(shop, 'checkout', '-q', '-b', 'checkout-words');
  shop.write({ 'words.txt': 'Pay now\n' });
  await git(shop, 'add', 'words.txt');
  await git(shop, 'commit', '-q', '-m', 'Say what the button does');
  const run = await send(shop, 'tinmug', 'Ada', false);

  const pages = { fix: '/tinmug', run, people: '/tinmug/people', keys: '/tinmug/keys' };
  for (const [size, width, height] of [['', 1280, 800], ['-phone', 390, 700]] as const) {
    for (const colorScheme of SCHEMES) {
      const page = await visit('Ada', '/tinmug', { viewport: { width, height }, colorScheme, deviceScaleFactor: 2 });
      for (const [name, path] of Object.entries(pages)) {
        await page.goto(server.address + path);
        await expect(title(page)).toContainText({ fix: 'All runs', run: 'places an order', people: '3 people', keys: '3 projects, 3 keys' }[name]!);
        if (name === 'fix') await expect(page.locator('.runs li').first()).toContainText('Say what the button does');
        if (name === 'run') await expect(page.locator('.shot img')).toBeVisible();
        await expect.poll(() => page.evaluate(() => [...document.images].every(image => image.complete && image.naturalWidth > 0))).toBe(true);
        await page.evaluate(() => document.fonts.ready);
        // On a phone the tests come first, and the screen where one failed is further down.
        if (name === 'run' && size) await title(page).evaluate(heading => heading.parentElement!.scrollIntoView());
        // Neither a key nor the start of one is in a picture.
        expect(await page.content()).not.toContain('everytest_key_');
        await page.screenshot({ path: join(__dirname, `.everytest/pictures/site/teams-${name}${size}-${colorScheme}.png`) });
        await looksGood(page, `tinmug-${name}`);
      }
    }
  }
});
