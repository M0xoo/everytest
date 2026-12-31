// Tests run in Rust or in Node, and JavaScript has to mean the same in both. Another answer could pass a test that should fail.
import { expect, test } from '../project';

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

test('texts and lists are searched from where the test says, in Rust as in Node', async ({ project }) => {
  project.write({ 'a.spec.ts': SPEC });
  const answers = async (runtime: string) => {
    project.env.EVERYTEST_RUNTIME = runtime;
    const { said, exitCode } = await project.check();
    expect(exitCode, said).toBe(0);
    if (runtime === 'native') expect(said).not.toContain('Node runs');
    const found = said.split('\n').filter((line) => line.trim().startsWith('= '));
    return Object.fromEntries(found.map((line) => line.trim().slice(2).split(/ (?=\[)/)));
  };
  const node = await answers('node');
  expect(Object.keys(node)).toHaveLength(10);
  expect(await answers('native')).toEqual(node);
});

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
