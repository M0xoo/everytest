// Somebody else's sandbox: what `everytest plugin check` finds, and that one that stays can take the place of ours.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { expect, Shop, test as base } from './shop';

const PLUGIN = readFileSync(join(__dirname, 'boxes.mjs'), 'utf8');

const test = base.extend({
  shop: async ({ shop, project }, use) => {
    shop.write({ 'boxes.mjs': PLUGIN });
    shop.env.XDG_CONFIG_HOME = project.at('config');
    const checksums = [createHash('sha256').update(PLUGIN).digest('hex')];
    project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums }) });
    await use(shop);
    await shop.run(['stop', '--all'], { HOME: join(shop.seen, 'box') });
  },
});

const examine = (shop: Shop, fault: string, env = {}) =>
  shop.run(['plugin', 'check', './boxes.mjs', `folder=${shop.seen}`, `fault=${fault}`], env);

test('ours keeps what the checks ask for', async ({ shop }) => {
  test.setTimeout(120_000);
  const { said, exitCode } = await shop.run(['plugin', 'check', 'folder']);
  expect(said).toContain('✓ keeps two at once apart');
  expect(said).toContain('✓ has the same files the next time');
  expect(said).toContain('✓ leaves nothing running when it is killed');
  expect(said).not.toContain('✗');
  expect(exitCode).toBe(0);
});

test('a new one passes, and runs what everytest.yml asks for', async ({ shop, project }) => {
  test.setTimeout(240_000);
  expect((await shop.run(['plugin', 'new', 'sandbox', 'ours.mjs'])).exitCode).toBe(0);
  const checked = await shop.run(['plugin', 'check', './ours.mjs', `folder=${shop.seen}`]);
  expect(checked.said).toContain('✓ goes on from what it kept, and changes do not come back\n');
  expect(checked.said).not.toContain('✗');
  expect(checked.exitCode).toBe(0);
  // The check also kills one, which cannot tidy up any more.
  const machines = () => readdirSync(shop.seen).filter((name) => name.startsWith('m-'));
  const before = machines();
  shop.edit('everytest.yml', 'sandbox:\n', `sandbox:\n  machine: { plugin: ./ours.mjs, folder: ${shop.seen} }\n`);
  const checksums = [createHash('sha256').update(project.read('shop/ours.mjs')).digest('hex')];
  project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums }) });
  for (const _ of [1, 2]) {
    const { said, exitCode } = await shop.check();
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  }
  expect(shop.setups()).toBe(1);
  expect(machines()).toEqual(before);
});

test('one of somebody else can pass, too, with or without `keep`', async ({ shop }) => {
  test.setTimeout(240_000);
  const { said, exitCode } = await examine(shop, 'none');
  expect(said).toContain('✓ goes on from what it kept, and changes do not come back\n');
  expect(said).not.toContain('✗');
  expect(exitCode).toBe(0);
  expect(said).toContain('✓ leads to services with `reach` (it has no `reach`, ');
  const keepless = await examine(shop, 'keepless');
  expect(keepless.said).toContain('it has no `keep`, so every run does the setup');
  expect(keepless.exitCode).toBe(0);
});

test('tries the places that `reach` answers with', async ({ shop }) => {
  test.setTimeout(240_000);
  const near = await examine(shop, 'near');
  expect(near.said).toContain('✓ leads to services with `reach`\n');
  expect(near.exitCode).toBe(0);
  const far = await examine(shop, 'far');
  expect(far.said).toContain('✓ leads to services with `reach` (it knows no way to the port of this check, ');
  expect(far.exitCode).toBe(0);
});

for (const [fault, says] of Object.entries({
  closed: '✗ lets EveryTest write to its folder in /tmp: EveryTest cannot start there: ',
  shared: '✗ keeps two at once apart: the second one had a file that the first one wrote',
  old: '✗ begins as new each time: a file of the one before was still there',
  pretends: '✗ refuses to begin as one that it never kept: it started one, though it has nothing with the name in `from`',
  linked: '✗ goes on from what it kept, and changes do not come back: one had what another one changed after `keep`',
  forgets: '✗ goes on from what it kept, and changes do not come back: with `from`, a file from before `keep` was not there',
  moves: 'so the setup runs again each time',
  astray: 'it gave the place 127.0.0.1:1, and in the machine that does not lead to what listens there',
  unasked: ' and answered for 1\n',
  orphans: '✗ leaves nothing running after `close`: still running 20 s later: ',
  detached: '✗ leaves nothing running when it is killed: still running 20 s later: ',
})) {
  test(`finds a sandbox with the fault "${fault}"`, async ({ shop }) => {
    test.setTimeout(240_000);
    const { said, exitCode } = await examine(shop, fault);
    for (const [, id] of said.matchAll(/sleep \((\d+)\)/g)) execFileSync('kill', [id]);
    expect(said).toContain(says);
    expect(exitCode).toBe(1);
  });
}

test('finds one that says that it stays, and does not', async ({ shop }) => {
  test.setTimeout(240_000);
  const { said, exitCode } = await examine(shop, 'gone', { STAYS: '1' });
  expect(said).toContain('✗ has the same files the next time');
  expect(exitCode).toBe(1);
});

test('goes no further when there can be none on this computer', async ({ shop }) => {
  const { said, exitCode } = await examine(shop, 'unable');
  expect(said).toContain('✗ can start on this computer');
  expect(said).toContain('the boxes are used up');
  expect(said).not.toContain('keeps two at once apart');
  expect(exitCode).toBe(1);
});

test('one that stays does what ours does: the setup is done once, and a failed test waits in it', async ({ shop }) => {
  shop.edit('everytest.yml', 'sandbox:\n', `sandbox:\n  machine: { plugin: ./boxes.mjs, folder: ${shop.seen} }\n`);
  shop.edit('a.spec.ts', "toBe('x')", 'toMatch(/^x+$/)');
  shop.edit('a.spec.ts', "  writeFileSync('left.txt'", "  expect(await (await request.get(url)).text()).toBe('xx');\n  writeFileSync('left.txt'");
  const first = await shop.run(['check', 'a.spec.ts'], { STAYS: '1' });
  expect(first.said).toContain('Sandbox: a box of ours that stays.');
  expect(first.exitCode).toBe(1);
  shop.edit('a.spec.ts', "toBe('xx')", 'toMatch(/^x+$/)');
  const second = await shop.run(['check', 'a.spec.ts'], { STAYS: '1' });
  expect(second.said).toContain('Carried on');
  expect(second.exitCode).toBe(0);
  expect(shop.setups()).toBe(1);
});
