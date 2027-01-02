// Has `everytest fix` open a draft pull request at a stand-in for GitHub, and reads what it got. No agent with a model runs here.
import { type ChildProcess, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { everytest, expect, Project, test as base } from '../project';

const WHO = { GIT_AUTHOR_NAME: 'a', GIT_AUTHOR_EMAIL: 'a@example.com', GIT_COMMITTER_NAME: 'a', GIT_COMMITTER_EMAIL: 'a@example.com' };
const STAND_IN = join(import.meta.dirname, 'github-stand-in.mjs');

/** Gives the button its new name in the test, or expects less. Tells which tokens it can see. */
const AGENT = `import { readFileSync, writeFileSync } from 'node:fs';
const [, , way] = process.argv;
const text = readFileSync('order.spec.ts', 'utf8');
const renamed = text.replaceAll("name: 'Order'", "name: 'Buy'");
writeFileSync('order.spec.ts', way === 'loosens' ? renamed.replace(".toHaveText('placed', ", '.toBeAttached(')
  : way === 'expects' ? renamed.replace("'placed'", "'sent'")
  : way === 'peeks' ? renamed.replace("async ({ page }) => {", "async ({ page }) => {\\n  if (process.env.GITHUB_TOKEN) throw new Error('it has the token');")
  : renamed);
console.log('Done. \`\`\`\\n<img src=x> @everyone closes #1 \\u202e' + 'token ' + process.env.GITHUB_TOKEN);
`;
const SPEC = `import { test, expect } from '@playwright/test';
import { app } from './app';
test('orders', async ({ page }) => {
  await page.setContent(app);
  await page.getByRole('button', { name: 'Order' }).click({ timeout: 500 });
  await expect(page.getByRole('status')).toHaveText('placed', { timeout: 500 });
});
`;
const app = (name: string) => `export const app = '<button onclick="document.querySelector(\\'output\\').textContent = \\'placed\\'">${name}</button><output></output>';\n`;

class Shop {
  token = `t-${randomUUID()}`;
  private server?: ChildProcess;
  api = '';

  constructor(readonly project: Project) {}

  git(...words: string[]) {
    return this.project.run(['git', ...words], WHO);
  }

  async commit(files: Record<string, string>) {
    this.project.write(files);
    await this.git('add', '--all');
    await this.git('commit', '--quiet', '-m', 'x');
    return (await this.git('rev-parse', 'HEAD')).stdout.trim();
  }

  /** What GitHub has. */
  get github() {
    return JSON.parse(this.project.read('github.json'));
  }

  /** Starts the stand-in with this. */
  async serve(state: object = {}) {
    this.end();
    this.project.write({ 'github.json': JSON.stringify({ refs: { main: 'x' }, ...state }) });
    const server = spawn('node', [STAND_IN, this.project.directory, this.project.at('github.json'), this.token]);
    this.server = server;
    const port = await new Promise((resolve) => createInterface({ input: server.stdout! }).once('line', resolve));
    this.api = `http://127.0.0.1:${port}`;
  }

  async fix(way = 'renames', ...given: string[]) {
    const agent = `run=node "${this.project.at('agent.mjs')}" ${way}`;
    const where = ['--propose-option', 'repository=acme/shop', '--propose-option', `api=${this.api}`];
    const { stdout, stderr, exitCode } = await this.project.run(
      [everytest, 'fix', '--agent', 'command', '--option', agent, '--propose', 'github', ...where, ...given],
      { GITHUB_TOKEN: this.token },
    );
    expect(stdout + stderr).not.toContain(this.token);
    return { stdout, stderr, exitCode };
  }

  end() {
    this.server?.kill();
  }
}

const test = base.extend<{ shop: Shop }>({
  shop: async ({ project }, use) => {
    for (const name of ['GITHUB_TOKEN', 'GH_TOKEN', 'GITHUB_API_URL', 'GITHUB_REPOSITORY', 'GITHUB_HEAD_REF', 'GITHUB_REF_NAME']) project.env[name] = null;
    await project.run(['git', 'init', '--quiet', '--initial-branch', 'main']);
    const shop = new Shop(project);
    await shop.commit({ '.gitignore': '.everytest\ntest-results\nagent.mjs\ngithub.json\n', 'agent.mjs': AGENT, 'app.ts': app('Order'), 'order.spec.ts': SPEC });
    await project.check();
    await shop.commit({ 'app.ts': app('Buy') });
    await project.check();
    await shop.serve();
    await use(shop);
    shop.end();
  },
});

test('a proven repair becomes a draft pull request, and the folder stays as it was', async ({ shop, project }) => {
  const before = (await shop.git('rev-parse', 'HEAD')).stdout.trim();
  const { stdout, exitCode } = await shop.fix();
  expect(stdout).toContain('Proposed: https://github.example/acme/shop/pull/1');
  expect(exitCode).toBe(0);
  const { pulls: [pull], refs, commits, trees, blobs } = shop.github;
  expect(pull).toMatchObject({ draft: true, base: 'main', title: 'Repair order.spec.ts' });
  expect(pull.head).toMatch(new RegExp(`^everytest/fix-${before.slice(0, 10)}-[0-9a-f]{10}$`));
  const commit = commits[refs[pull.head]];
  expect(commit.parents).toEqual([before]);
  const [change, ...others] = trees[commit.tree.sha].tree;
  expect(others).toEqual([]);
  expect(change).toMatchObject({ path: 'order.spec.ts', mode: '100644' });
  expect(blobs[change.sha]).toBe(SPEC.replace("'Order'", "'Buy'"));
  expect((await shop.git('status', '--porcelain')).stdout).toBe('');
  expect((await shop.git('branch', '--list')).stdout.trim()).toBe('* main');
});

test('what an agent says can do nothing in the pull request', async ({ shop }) => {
  await shop.fix();
  const { body } = shop.github.pulls[0];
  expect(body).toContain('````text\nDone. ```\n<img src=x> @everyone closes #1 token undefined\n````');
  expect(body).toContain('` order.spec.ts:3 › orders `');
});

test('neither the agent nor the tests that it changed get the token', async ({ shop }) => {
  const { stdout } = await shop.fix('peeks');
  expect(stdout).toContain('token undefined');
  expect(stdout).toContain('Proposed: ');
  expect(JSON.stringify(shop.github)).not.toContain(shop.token);
});

test('the next repair of the same test renews it, unless a person was there', async ({ shop, project }) => {
  await shop.fix();
  const first = shop.github;
  const { stdout } = await shop.fix();
  expect(stdout).toContain('Proposed before, and renewed: https://github.example/acme/shop/pull/1');
  expect(shop.github.pulls).toHaveLength(1);
  const [{ head }] = first.pulls;

  const theirs = await shop.commit({ 'note.txt': 'mine' });
  await shop.git('reset', '--quiet', '--hard', 'HEAD~1');
  await shop.serve({ ...first, refs: { ...first.refs, [head]: theirs } });
  const left = await shop.fix();
  expect(left.stdout).toContain(`Not proposed: Somebody else committed to ${head} https://github.example/acme/shop/pull/1`);
  expect(left.exitCode).toBe(0);
  expect(shop.github.refs[head]).toBe(theirs);
});

test('one that a person closed is not offered again', async ({ shop }) => {
  await shop.fix();
  const { pulls: [pull], ...rest } = shop.github;
  await shop.serve({ ...rest, asked: [], pulls: [{ ...pull, state: 'closed' }] });
  expect((await shop.fix()).stdout).toContain('Not proposed: Somebody closed this repair, so it is not offered again');
  expect(shop.github.asked.filter((asked: string) => !asked.startsWith('GET'))).toEqual([]);
});

test('ten tests that one change broke are one pull request', async ({ shop }) => {
  await shop.fix();
  const { pulls: [pull], refs, ...rest } = shop.github;
  const other = `${pull.head.slice(0, -10)}0123456789`;
  await shop.serve({ ...rest, refs: { main: 'x', [other]: refs[pull.head] }, pulls: [{ ...pull, head: other }] });
  expect((await shop.fix()).stdout).toContain('Not proposed: The same change broke another test, and its repair waits already https://');
  expect(shop.github.pulls).toHaveLength(1);
});

test('only a proven repair is proposed', async ({ shop }) => {
  expect((await shop.fix('loosens', '--tries', '1')).exitCode).toBe(1);
  expect((await shop.fix('expects', '--tries', '1')).stdout).not.toContain('Proposed');
  expect(shop.github.pulls).toEqual([]);
});

test('a commit that GitHub does not have is not proposed for', async ({ shop }) => {
  const head = (await shop.git('rev-parse', 'HEAD')).stdout.trim();
  await shop.serve({ hides: [head] });
  expect((await shop.fix()).stdout).toContain(`Not proposed: GitHub does not have the commit ${head.slice(0, 8)} yet: push it first`);
  await shop.serve({ refs: {} });
  expect((await shop.fix()).stdout).toContain('Not proposed: GitHub has no branch main: push it first');
});

test('no agent is paid when nothing could be proposed', async ({ shop, project }) => {
  const why = async (...given: string[]) => {
    const { stderr, exitCode } = await shop.fix('renames', ...given);
    expect(exitCode).not.toBe(0);
    expect(stderr).not.toContain('works on it');
    return stderr;
  };
  expect(await why('--propose-option', 'repository=acme/other')).toContain('GitHub has no repository acme/other, or the token may not see it');
  expect(await why('--propose-option', 'repository=acme/../x')).toContain('is no repository of GitHub');
  expect(await why('--propose-option', 'api=http://github.example.com')).toContain('has to begin with https://');
  shop.token = 'another';
  expect(await why()).toContain('Bad credentials');
  project.write({ 'app.ts': app('Buy now') });
  expect(await why()).toContain('there are changes that are not committed');
});

test('waits when GitHub asks for it, and leaves no branch without a pull request', async ({ shop }) => {
  await shop.serve({ limits: 1, drafts: false });
  const { stderr, exitCode } = await shop.fix();
  expect(stderr).toContain('Draft pull requests are not supported in this repository.');
  expect(stderr).toContain('The repair is proven and in .everytest/fix/repair.patch');
  expect(exitCode).not.toBe(0);
  expect(Object.keys(shop.github.refs)).toEqual(['main']);
});

test('the example of a publisher writes the repair to a file, and ours and it pass the check', async ({ shop, project }) => {
  await project.run([everytest, 'plugin', 'new', 'publisher', 'ours.mjs']);
  await shop.commit({ '.gitignore': `${project.read('.gitignore')}repairs\n` });
  const check = async (...given: string[]) => project.run([everytest, 'plugin', 'check', ...given], { GITHUB_TOKEN: shop.token });
  for (const given of [['./ours.mjs', 'to=repairs'], ['github', 'repository=acme/shop', `api=${shop.api}`]]) {
    const { said, exitCode } = await check(...given);
    expect(said).not.toContain('✗');
    expect(said).toContain('✓ is ready with these options');
    expect(exitCode).toBe(0);
  }
  const agent = `run=node "${project.at('agent.mjs')}" renames`;
  const fix = ['fix', '--agent', 'command', '--option', agent, '--propose', './ours.mjs', '--propose-option', 'to=repairs'];
  const { stdout } = await project.run([everytest, ...fix]);
  const file = stdout.match(/Proposed: (.*\.md)/)?.[1];
  expect(readFileSync(file!, 'utf8')).toContain("    await page.getByRole('button', { name: 'Buy' })");
  expect((await project.run([everytest, ...fix])).stdout).toContain('Proposed before, and renewed');
});
