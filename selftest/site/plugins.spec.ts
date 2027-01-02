// What a plugin can do, on its page and in the skill, and the plugin that the guide builds.
import { CATALOG, PAGES, SKILL, blocks, expect, read, steady, test } from './docs';
import { dirname, join } from 'node:path';

const HELLO = '{"id":1,"method":"hello","params":{"protocol":1}}\n';

for (const { id, program } of CATALOG.filter((plugin) => plugin.actions)) {
  test(`${program} does what its page says`, async ({ shop }) => {
    test.skip(id === 'desktop' && process.platform !== 'darwin', 'it only runs on a Mac');
    // It stops when its input ends, so that is held open until it has answered.
    const file = join(dirname(process.env.EVERYTEST_UNDER_TEST!), program);
    const { stdout } = await shop.run(['sh', '-c', '{ cat; sleep 1; } | "$0"', file], { input: HELLO });
    const { actions } = JSON.parse(stdout).result;
    expect(JSON.parse(read(`site/plugins/${id}.actions.json`))).toEqual(actions);
    const row = read(SKILL).split('\n').find((line) => line.startsWith('| `') && line.split('|')[1].includes(`\`${id}\``))!;
    const told = [...row.split('|').slice(2).join('|').matchAll(/`(\w+)`/g)].map(([, name]) => name);
    expect(told.filter((name) => !actions.some((action) => action.name === name))).toEqual([]);
  });
}

const GUIDE = 'site/docs/write-a-plugin.md';
const text = read(GUIDE);
const tabs = [...text.matchAll(/<section data-tab="(\w+)">/g)].map((found) => ({ language: found[1], line: text.slice(0, found.index).split('\n').length }));
const RUNS = { Python: ['python3'], JavaScript: ['node'], Ruby: ['ruby', '-rsqlite3'], Go: ['go'], Rust: ['cargo'] };

for (const [i, { language, line }] of tabs.entries()) {
  test(`the plugin of the guide in ${language}`, async ({ shop }) => {
    // These two download what they build with.
    test.skip(['Go', 'Rust'].includes(language) && !process.env.BUILD_PLUGINS, 'BUILD_PLUGINS=1 builds it');
    test.setTimeout(300_000);
    if (language === 'Ruby') test.skip((await shop.run(['ruby', '-rsqlite3', '-e', '0'])).exitCode !== 0, 'the sqlite3 gem is not installed');
    const code = blocks(GUIDE);
    for (const block of code.filter((block) => block.line > line && block.line < (tabs[i + 1]?.line ?? line + 60) && block.name)) {
      const isSpec = block.name.endsWith('.spec.ts');
      shop.write(isSpec ? block.name : `plugin/${block.name}`, block.code);
    }
    const guide = code.find((block) => block.name === 'tests/orders.spec.ts')!.code;
    shop.write('tests/orders.spec.ts', `${guide}
test('fails', async ({ sqlite }) => {
  await sqlite.run('create table orders (id integer, state text)');
  await expect(sqlite).not.toHaveRow('select 1 from orders where id = ?', [9], { timeout: 300 });
  await expect(sqlite).not.toHaveRow('select 1 from orders');
  await expect(sqlite).toHaveRow('select 1 from orders where id = 9', { timeout: 300 });
});
`);
    let folder = `${shop.folder}/plugin`;
    if (language === 'Go') {
      const build = await shop.run(['sh', '-c', `cd plugin && ${code.find((block) => block.lang === 'sh' && block.code.includes('go mod'))!.code.trim().replaceAll('\n', ' && ')}`]);
      expect(build.exitCode, build.said).toBe(0);
    } else if (language === 'Rust') {
      const local = `s#git = "https://github.com/M0xoo/everytest"#path = "${process.cwd()}/../../crates/plugin-sdk"#`;
      const build = await shop.run(['sh', '-c', `cd plugin && sed -i.bak '${local}' Cargo.toml && cargo build --release`]);
      expect(build.exitCode, build.said).toBe(0);
      folder += '/target/release';
    } else {
      await shop.run(['chmod', '+x', 'plugin/everytest-sqlite']);
    }
    const env = { PATH: `${folder}:${process.env.PATH}` };
    const checked = await shop.run(['everytest', 'plugin', 'check', 'sqlite'], { env });
    expect(checked.exitCode, checked.said).toBe(0);
    const { said } = await shop.run(['everytest', 'check', '--continue', 'never'], { env });
    expect(said).toContain('1 failed, 1 passed');
    const shown = steady(code.find((block) => block.lang === 'out')!.code).trim();
    for (const part of shown.split('\n').filter(Boolean)) expect(steady(said)).toContain(part);
  });
}

test('read_docs has every page as it is', async ({ shop }) => {
  const call = (id: number, method: string, params: object) => JSON.stringify({ jsonrpc: '2.0', id, method, params });
  const input = [
    call(0, 'initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'docs', version: '1' } }),
    '{"jsonrpc":"2.0","method":"notifications/initialized"}',
    call(1, 'tools/list', {}),
    ...PAGES.map((page, i) => call(i + 2, 'tools/call', { name: 'read_docs', arguments: { page } })),
  ];
  // It stops when its input ends, so that is held open until everything is answered.
  const script = `{ cat; sleep 3; } | "$0" mcp`;
  const { stdout } = await shop.run(['sh', '-c', script, process.env.EVERYTEST_UNDER_TEST!], { input: `${input.join('\n')}\n` });
  const answers = new Map(stdout.trim().split('\n').map((line) => JSON.parse(line)).map((answer) => [answer.id, answer.result]));
  const tools = answers.get(1).tools.map((tool) => tool.name);
  // A server has tools of its own, in a part of their own.
  const [, before, ofServer, after] = read('site/docs/mcp.md').match(/^([^]*?)(\n## The runs on your team's server\n[^]*?)(\n## [^]*)$/)!;
  const named = (text: string) => [...text.matchAll(/^\| `(\w+)` \|/gm)].map(([, name]) => name).sort();
  expect(named(before + after)).toEqual(tools.sort());
  expect(named(ofServer)).toEqual([...read('crates/server/src/mcp.rs').matchAll(/^ {12}"name": "(\w+)",$/gm)].map(([, name]) => name).sort());
  const listed = answers.get(1).tools.find((tool) => tool.name === 'read_docs').inputSchema.properties.page.description;
  for (const [i, page] of PAGES.entries()) {
    expect(answers.get(i + 2).content[0].text.startsWith(read(`site/docs/${page}.md`)), page).toBe(true);
    expect(listed).toContain(page);
  }
});
