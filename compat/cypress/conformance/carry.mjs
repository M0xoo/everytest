// Fails a component test, changes it or its component, and checks what the next run does again and what it does not.
// Then an agent tries steps of a component test, one call after the other.
// usage: node carry.mjs <everytest> [webpack|next]   (with the packages of this folder installed)
import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import versions from './version.js';

const program = resolve(process.argv[2]);
const here = fileURLToPath(new URL('.', import.meta.url));
const MOUNTED = ['mounted', 'clicked'];

const log = [];
const server = createServer(({ url }, response) => {
  log.push(url.slice(1));
  response.writeHead(200, { 'access-control-allow-origin': '*' }).end();
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const tell = `const tell = (what) => void fetch('http://127.0.0.1:${server.address().port}/' + what);`;

const test = (name, element) => `import Steps from './${name}';
const word = 'wrong';
it('counts', () => {
  cy.mount(${element});
  cy.get('b').should('have.text', '2');
  cy.wait(1100);
  cy.get('button').click();
  cy.get('output').then(($one) => expect($one.text()).to.equal('1'));
  cy.get('i').should('have.text', word);
  cy.get('@add').should('have.been.calledOnceWith', 1);
});
`;
const KINDS = {
  react: {
    mount: versions.major < 14 ? 'cypress/react18' : 'cypress/react',
    plugin: '@vitejs/plugin-react',
    webpack: `module: { rules: [{ test: /\\.jsx$/, loader: 'babel-loader', options: { presets: [['@babel/preset-react', { runtime: 'automatic' }]] } }] }`,
    component: 'Steps.jsx',
    source: `import { useEffect, useState } from 'react';
${tell}
export default ({ items, onAdd }) => {
  const [count, setCount] = useState(0);
  useEffect(() => tell('mounted'), []);
  window.add = () => setCount((now) => now + 1);
  return <><b>{items.length}</b><button onClick={() => { tell('clicked'); onAdd(count + 1); setCount(count + 1); }}>add</button><output>{count}</output><i>right</i></>;
};
`,
    spec: 'steps.cy.jsx',
    test: test('Steps.jsx', "<Steps items={['a', 'b']} onAdd={cy.stub().as('add')} />"),
    handler: ["cy.stub().as('add')", '() => {}'],
    tried: "<Steps items={['a']} onAdd={() => {}} />",
  },
  vue: {
    mount: 'cypress/vue',
    plugin: '@vitejs/plugin-vue',
    webpack: `module: { rules: [{ test: /\\.vue$/, loader: 'vue-loader' }] }, plugins: [new (require('vue-loader').VueLoaderPlugin)()]`,
    component: 'Steps.vue',
    source: `<script setup>
import { onMounted, ref } from 'vue';
const { items } = defineProps(['items']);
const emit = defineEmits(['add']);
const count = ref(0);
${tell}
onMounted(() => tell('mounted'));
window.add = () => count.value++;
const add = () => { tell('clicked'); emit('add', ++count.value); };
</script>
<template><b>{{ items.length }}</b><button @click="add">add</button><output>{{ count }}</output><i>right</i></template>
`,
    spec: 'steps.cy.js',
    test: test('Steps.vue', "Steps, { props: { items: ['a', 'b'], onAdd: cy.stub().as('add') } }"),
    handler: ["cy.stub().as('add')", '() => {}'],
    tried: "Steps, { props: { items: ['a'] } }",
  },
};

const FIX = ["'have.text', word", "'have.text', 'right'"];
const WAITS = 'It waits where it stopped';
const CARRIED = 'Carried on from where the test stopped:\n';
const over = (why) => new RegExp(`Starting over: [^\\n]*${why}`);
const CASES = [
  { name: 'the test is fixed: it goes on with the component that is there', edits: [['spec', ...FIX]], said: CARRIED, exitCode: 0 },
  { name: 'the fixed test loads a file that it did not before', edits: [['spec', "'have.text', word);", "'have.text', 'right').then(() => import('./more.json')).then((more) => expect(more.default.word).to.equal('more'));"]], said: CARRIED, exitCode: 0 },
  { name: 'nothing is fixed', edits: [], said: over('nothing in the test changed'), exitCode: 1 },
  { name: 'the component is changed', edits: [['spec', ...FIX], ['component', "right</i>", "right</i><u>new</u>"]], said: over('Steps\\.\\w+ changed'), exitCode: 0 },
  { name: 'the component is given something else', edits: [['spec', ...FIX], ['spec', "'a', 'b'", "'b', 'c'"]], said: over('not what it has'), exitCode: 0 },
  { name: 'something outside of the test is changed', edits: [['spec', "= 'wrong'", "= 'right'"]], said: over('changed outside of this test'), exitCode: 0 },
  { name: 'the component has a function of the test', before: [['spec', "cy.get('@add')", "// cy.get('@add')"], ['spec', 'handler']], edits: [['spec', ...FIX]], said: over('not what it has'), exitCode: 0 },
  { name: 'a callback that changes the component is never done twice', before: [['spec', "expect($one.text()).to.equal('1')", 'void window.add()']], edits: [['spec', ...FIX]], isNotKept: true, exitCode: 0 },
];

const run = (folder, ...given) =>
  new Promise((done) => {
    log.length = 0;
    const { CI, ...env } = process.env;
    const child = spawn(program, ['check', '--component', ...given], { cwd: folder, env: { ...env, XDG_CACHE_HOME: join(folder, 'cache') } });
    let said = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => (said += data));
    child.on('close', (exitCode) => done({ said, exitCode, log: [...log] }));
  });

/** What an agent does with the project. Answers what was wrong. */
const byAgent = async (folder, component, tried) => {
  log.length = 0;
  const { CI, ...env } = process.env;
  const child = spawn(program, ['mcp'], { cwd: folder, env: { ...env, XDG_CACHE_HOME: join(folder, 'cache') }, stdio: ['pipe', 'pipe', 'inherit'] });
  const waiting = new Map();
  createInterface({ input: child.stdout }).on('line', (line) => {
    const { id, result, error } = JSON.parse(line);
    waiting.get(id)?.(error ? { content: [{ text: error.message }] } : result);
  });
  const send = (message) => child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  let last = 0;
  const ask = (method, params) => new Promise((done) => {
    waiting.set(++last, done);
    send({ id: last, method, params });
  });
  await ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'carry', version: '1' } });
  send({ method: 'notifications/initialized' });
  const wrong = [];
  const call = async (name, given, ...wanted) => {
    const text = (await ask('tools/call', { name, arguments: given })).content.map((one) => one.text).join('\n');
    for (const one of wanted) if (!one.test(text)) wrong.push(`${name} ${JSON.stringify(given)} did not say ${one}:\n${text}`);
  };
  await call('try_steps', { component: true, code: `import Steps from './${component}';\ncy.mount(${tried});` }, /✓ done/, /add/);
  await call('try_steps', { code: "cy.get('button').click();\ncy.get('i').should('have.text', 'left', { timeout: 100 });" }, /✗ stopped/, /right/);
  await call('try_steps', { code: "cy.get('output').should('have.text', '1');" }, /^(?!.*Started)[^]*✓ done/);
  if (`${log}` !== `${MOUNTED}`) wrong.push(`the steps did ${log}`);
  await call('list_tests', { component: true }, /steps\.cy\.jsx?:3[^]*counts/);
  await call('run_tests', { component: true }, /steps\.cy\.jsx?:3[^]*to have text 'wrong'/, /1 failed/);
  child.stdin.end();
  child.kill();
  return wrong;
};

let failed = 0;
const runs = [...Object.entries(KINDS).flatMap(([framework, one]) => ['vite', 'webpack'].map((bundler) => ({ ...one, framework, bundler, kind: `${framework} with ${bundler}` }))), { ...KINDS.react, framework: 'next', bundler: 'webpack', kind: 'react with next' }].filter(({ kind }) => kind.includes(process.argv[3] ?? ''));
for (const { framework, bundler, kind, mount, plugin, webpack, component, source, spec, test, handler, tried } of runs) {
  const config = framework === 'next' ? '' : bundler === 'vite'
    ? `viteConfig: async () => ({ configFile: false, plugins: [(await import('${plugin}')).default()] })`
    : `webpackConfig: () => ({ mode: 'development', resolve: { extensions: ['.js', '.jsx', '.vue'] }, ${webpack} })`;
  const folder = mkdtempSync(join(here, 'carried-'));
  const files = { component: join(folder, component), spec: join(folder, spec) };
  const edit = ([file, from, to]) => {
    if (from === 'handler') [from, to] = handler;
    const text = readFileSync(files[file], 'utf8');
    if (!text.includes(from)) throw new Error(`nothing to edit: ${from}`);
    writeFileSync(files[file], text.replace(from, to));
  };
  mkdirSync(join(folder, 'support'));
  if (framework === 'next') mkdirSync(join(folder, 'pages'));
  writeFileSync(join(folder, 'more.json'), '{ "word": "more" }');
  writeFileSync(join(folder, 'package.json'), `{ "devDependencies": { "cypress": "${versions.version}" } }`);
  writeFileSync(join(folder, 'cypress.config.js'), `module.exports = { defaultCommandTimeout: 700, component: {
  specPattern: '*.cy.*', supportFile: 'support/component.js', indexHtmlFile: 'support/index.html',
  devServer: { framework: '${framework}', bundler: '${bundler}', ${config} },
} };`);
  writeFileSync(join(folder, 'support/component.js'), `import { mount } from '${mount}';\nCypress.Commands.add('mount', mount);\n`);
  writeFileSync(join(folder, 'support/index.html'), '<!DOCTYPE html><body><div data-cy-root></div></body>');
  for (const { name, before = [], edits, said, isNotKept, exitCode } of CASES) {
    writeFileSync(files.component, source);
    writeFileSync(files.spec, test);
    before.forEach(edit);
    const first = await run(folder);
    edits.forEach(edit);
    const second = await run(folder);
    const wrong = [
      first.exitCode !== 1 && `the first run ended with ${first.exitCode}`,
      `${first.log}` !== `${MOUNTED}` && `the first run did ${first.log}`,
      first.said.includes(WAITS) === Boolean(isNotKept) && (isNotKept ? 'it was kept' : 'it was not kept'),
      second.exitCode !== exitCode && `the second run ended with ${second.exitCode}`,
      // After a test was carried on to its end all runs once more.
      `${second.log}` !== `${MOUNTED}` && `the second run did ${second.log}`,
      said && !(typeof said === 'string' ? second.said.includes(said) : said.test(second.said)) && `it did not say ${said}`,
    ].filter(Boolean);
    failed += wrong.length > 0;
    console.log(`${wrong.length ? '✗' : '✓'} ${kind}: ${name}${wrong.map((one) => `\n    ${one}`).join('')}`);
    if (wrong.length) console.log(first.said.replace(/^/gm, '    1 | '), second.said.replace(/^/gm, '    2 | '));
  }
  writeFileSync(files.component, source);
  writeFileSync(files.spec, test);
  const wrong = await byAgent(folder, component, tried);
  failed += wrong.length > 0;
  console.log(`${wrong.length ? '✗' : '✓'} ${kind}: an agent goes on with the component that it mounted${wrong.map((one) => `\n    ${one}`).join('')}`);
  await new Promise((done) => spawn(program, ['stop'], { cwd: folder, env: { ...process.env, XDG_CACHE_HOME: join(folder, 'cache') } }).on('close', done));
  rmSync(folder, { recursive: true, force: true });
}
server.close();
const all = (CASES.length + 1) * runs.length;
console.log(failed ? `${failed} of ${all} failed` : `${all} of ${all} as they should be`);
process.exitCode = failed ? 1 : 0;
