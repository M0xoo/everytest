// Tests run in Rust or in Node, and JavaScript has to mean the same in both. Another answer could pass a test that should fail.
import { expect, type Project, test } from '../project';

const SPEC = `import { test } from 'everytest';
const PLACES: any[] = [undefined, null, NaN, '2', 1.7, -1.7, -0.5, ...Array.from({ length: 25 }, (_, at) => at - 12), Infinity, -Infinity];
const TEXTS = ['', 'a', 'abcabc', 'é😀a😀é'];
const PARTS = ['', 'a', 'abc', 'c', '😀', 'é', 'undefined'];
const LISTS = [[], [1], [1, 2, 1, NaN, undefined, 2]];
const ITEMS = [1, 2, 3, NaN, undefined];
const answers: Record<string, unknown[]> = {};
const note = (name: string, answer: unknown) => (answers[name] ??= []).push(answer);

test('answers', () => {
  for (const text of TEXTS) {
    for (const part of PARTS) {
      note('text.indexOf', [text.indexOf(part), ...PLACES.map((at) => text.indexOf(part, at))]);
      note('text.lastIndexOf', [text.lastIndexOf(part), ...PLACES.map((at) => text.lastIndexOf(part, at))]);
      note('text.includes', [text.includes(part), ...PLACES.map((at) => text.includes(part, at))]);
      note('text.startsWith', [text.startsWith(part), ...PLACES.map((at) => text.startsWith(part, at))]);
      note('text.endsWith', [text.endsWith(part), ...PLACES.map((at) => text.endsWith(part, at))]);
    }
  }
  for (const list of LISTS) {
    for (const item of ITEMS) {
      note('list.indexOf', [list.indexOf(item), ...PLACES.map((at) => list.indexOf(item, at))]);
      note('list.lastIndexOf', [list.lastIndexOf(item), ...PLACES.map((at) => list.lastIndexOf(item, at))]);
      note('list.includes', [list.includes(item), ...PLACES.map((at) => list.includes(item, at))]);
    }
    note('list.fill', [[...list].fill(9), ...PLACES.map((from) => [...list].fill(9, from))]);
    for (const from of PLACES) note('list.fill to', PLACES.map((to) => [...list].fill(9, from, to)));
  }
  for (const [name, all] of Object.entries(answers)) console.log('= ' + name + ' ' + JSON.stringify(all));
});`;

const MORE = `import { test } from 'everytest';
const show = (value: unknown) => JSON.stringify(value, (_, part) => (typeof part === 'number' && !Number.isFinite(part) ? String(part) : part));
const answers: Record<string, unknown> = {
  'Math.max': [Math.max(1, NaN), Math.min(NaN, 1), Math.max(), Math.max(1, undefined as any), Math.min(2, '1' as any)],
  'hypot': [Math.hypot(3, 4), Math.hypot(1, 2, 3), Math.hypot(NaN, Infinity), Math.hypot(0.1, 0.2, 0.3), Math.hypot()],
  'power': [1 ** NaN, Math.pow(1, Infinity), 2 ** 10],
  'lengths': ['é😀a'.length, '😀'.charCodeAt(1), 'a😀b'.slice(3), 'a😀b'.indexOf('b'), '😀'.padStart(4, '-'), '😀b'.at(-1), 'a 😀 [b'.split(/ (?=\\[)/), 'x😀y'.match(/x.*/)?.[0], ('a' as any).name],
  'toFixed': [(1.005).toFixed(2), (2.5).toFixed(0), (1e21).toFixed(2), (-0.5).toFixed(0), (1.45).toFixed(1)],
  'localeCompare': [['b', 'a', 'B', 'A', '_', '1'].sort((a, b) => a.localeCompare(b)), 'a'.localeCompare('B'), 'a'.localeCompare('A')],
  'replace': [
    'a-b-c'.replace(/-(.)/g, (all, one, at, text) => [all, one, at, text].join('|')),
    'a-b'.replace('-', (all, at, text) => [all, at, text].join('|')),
    'John Smith'.replace(/(\\w+) (\\w+)/, "$2 $1 $& $$ $\` $'"),
  ],
  'parseInt': [parseInt('11', true as any), parseInt('11', '2' as any), parseInt('0x1f'), parseFloat('-Infinityx'), Number(), isNaN('x' as any)],
};

test('answers', () => {
  const all = /a/g;
  answers['lastIndex'] = [all.test('aba'), all.lastIndex, all.test('aba'), all.lastIndex, all.test('aba'), all.lastIndex];
  const found: unknown[] = [];
  for (let match; (match = all.exec('aba')); ) found.push(match.index);
  answers['exec'] = found;
  for (const [name, answer] of Object.entries(answers)) console.log('= ' + name + ' ' + show(answer));
});`;

const answers = async (project: Project, runtime: string) => {
  project.env.EVERYTEST_RUNTIME = runtime;
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
  if (runtime === 'native') expect(said).not.toContain('Node runs');
  const found = said.split('\n').filter((line) => line.trim().startsWith('= '));
  return Object.fromEntries(found.map((line) => line.trim().slice(2).split(/ (?=\[)/)));
};

for (const [title, spec, count] of [
  ['texts and lists are searched from where the test says', SPEC, 10],
  ['numbers, texts and patterns give the same answers', MORE, 10],
] as const) {
  test(`${title}, in Rust as in Node`, async ({ project }) => {
    project.write({ 'a.spec.ts': spec });
    const node = await answers(project, 'node');
    expect(Object.keys(node)).toHaveLength(count);
    expect(await answers(project, 'native')).toEqual(node);
  });
}

const TAGGED = `import { test } from 'everytest';
test.describe('a group @in', { tag: '@slow', annotation: { type: 'issue', description: 'of the group' } }, () => {
  test('one @quick', { tag: ['@given', '@quick'], annotation: { type: 'note' } }, ({}, info) => {
    console.log('= ' + JSON.stringify([info.title, info.tags, info.annotations.map(({ type }) => type)]));
  });
});
test('two', { tag: '@given' }, () => {});
test('three', () => {});`;

type Suite = { suites?: Suite[]; specs?: { title: string; tags: string[] }[] };
const specsOf = (suite: Suite): [string, string[]][] =>
  [...(suite.specs ?? []).map(({ title, tags }): [string, string[]] => [title, tags]), ...(suite.suites ?? []).flatMap(specsOf)];

for (const runtime of ['native', 'node']) {
  test(`a tag given apart is found, and is not in the title: ${runtime}`, async ({ project }) => {
    project.write({ 'a.spec.ts': TAGGED });
    project.env.EVERYTEST_RUNTIME = runtime;
    const found = async (...given: string[]) => specsOf(JSON.parse((await project.check('--reporter=json', ...given)).stdout));
    const one = ['one @quick', ['in', 'slow', 'quick', 'given', 'quick']];
    expect((await found()).sort()).toEqual([one, ['three', []], ['two', ['given']]]);
    expect(await found('--grep=@slow')).toEqual([one]);
    expect((await found('--grep-invert=@given')).map(([title]) => title)).toEqual(['three']);
    const { said } = await project.check('--grep=@slow', '--reporter=line');
    expect(said).toContain('= ["one @quick",["@in","@slow","@quick","@given","@quick"],["issue","note"]]');
  });
}
