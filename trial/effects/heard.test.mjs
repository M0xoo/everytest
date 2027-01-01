import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { compare } from './heard.mjs';

const file = join(mkdtempSync(join(tmpdir(), 'heard-')), 'seen');
const program = `const { createServer } = require('node:http');
const server = createServer(async (request, response) => {
  let text = '';
  for await (const chunk of request) text += chunk;
  response.setHeader('set-cookie', 'a=1; Path=/; Expires=Fri, 01 Jan 2027 20:00:00 GMT');
  response.end(text.toUpperCase());
}).listen(0, '127.0.0.1', async () => {
  const at = 'http://127.0.0.1:' + server.address().port;
  const answer = await fetch(at + '/do?x=1', { method: 'POST', body: 'héllo', headers: { cookie: 'b=2' } });
  if ((await answer.text()) !== 'HÉLLO') process.exit(3);
  await fetch(at + '/en').then((one) => one.text());
  server.close();
});`;
execFileSync(process.execPath, ['--require', join(import.meta.dirname, 'heard.cjs'), '-e', program], { env: { ...process.env, SEEN_FILE: file } });
const heard = readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line));

test('hears requests and answers, and disturbs neither', () => {
  const [post, get] = heard;
  assert.deepEqual([post.method, post.url, post.body, post.headers.cookie, post.status, post.cookies, post.isWhole], ['POST', '/do?x=1', 'héllo', 'b=2', 200, ['a=1; Path=/'], true]);
  assert.deepEqual([get.method, get.url, get.body], ['GET', '/en', '']);
});
test('the same is the same', () => assert.deepEqual(compare([heard, heard, heard], heard).problems, []));
const [post, get] = heard;
for (const [what, mine] of Object.entries({
  'one missing': [get], 'one twice': [post, post, get], 'another order': [get, post], 'another body': [{ ...post, body: 'hello' }, get],
  'another cookie': [{ ...post, headers: { ...post.headers, cookie: 'b=3' } }, get], 'another answer': [{ ...post, status: 500 }, get],
})) test(`finds ${what}`, () => assert.ok(compare([heard, heard, heard], mine).problems.length));

const form = (boundary, text) => ({ ...post, headers: { 'content-type': `multipart/form-data; boundary=${boundary}` }, body: `--${boundary} ${text}` });
test('a boundary may differ, the form may not', () => {
  const theirs = ['one', 'two', 'three'].map((boundary) => [form(boundary, 'task')]);
  assert.deepEqual(compare(theirs, [form('four', 'task')]).problems, []);
  assert.ok(compare(theirs, [form('four', 'tas')]).problems.length);
});
test('the time in a text may differ', () => {
  const typed = (time) => [{ ...post, body: `Task ${time}` }];
  assert.equal(compare([1798840159668, 1798840177035, 1798840197035].map(typed), typed(1798840199999)).kind, 'same');
});
test('tells what came at the end, and what differs by itself', () => {
  const page = (name) => ({ ...get, url: `/${name}` });
  const theirs = [[post, get], [post, get], [post, get]];
  assert.equal(compare(theirs, [post, get, page('last')]).kind, 'end');
  assert.equal(compare(theirs, [post]).kind, 'end');
  assert.equal(compare(theirs, [get]).kind, 'different');
  assert.equal(compare(theirs, [post, get, post]).kind, 'different');
  const jumps = ['a', 'b', 'c'].map((name) => [get, page(name)]);
  assert.equal(compare(jumps, [get, page('d')]).kind, 'varies');
  assert.equal(compare(jumps, [get]).kind, 'different');
  assert.equal(compare(jumps, [page('d')]).kind, 'different');
});
test('tells another router state, and not by its hash', () => {
  const page = (hash, state) => [{ ...get, url: `/en?_rsc=${hash}`, headers: { rsc: '1', 'next-router-state-tree': encodeURIComponent(state) } }];
  const theirs = [page('a', '["x"]'), page('a', '["x"]'), page('a', '["x"]')];
  assert.deepEqual(compare(theirs, page('a', '["x"]')).states, []);
  const { problems, states } = compare(theirs, page('b', '["y"]'));
  assert.deepEqual([problems.length, states.length], [0, 1]);
});
