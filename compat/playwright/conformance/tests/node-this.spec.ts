import { spawn } from 'node:child_process';
import { EventEmitter, once } from 'node:events';
import { createServer, get } from 'node:http';
import { connect, createServer as listen, type AddressInfo } from 'node:net';
import { Writable } from 'node:stream';
import { test, expect } from '@playwright/test';

test('a listener is called on what it listens to: a request, its answer and the server', async () => {
  const seen: Record<string, boolean> = {};
  const server = createServer(function (request, response) {
    seen.server = this === server;
    response.on('finish', function () { seen.response = this === response; });
    if (request.url === '/there') response.end('here');
  });
  server.on('listening', function () { seen.listening = this === server; });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address() as AddressInfo;
  const there = get({ host: '127.0.0.1', port, path: '/there' }, function (answer) {
    seen.request = this === there;
    answer.on('data', function () { seen.answer = this === answer; }).on('end', function () { seen.end = this === answer; });
  });
  await once(there, 'close');
  const late = get({ host: '127.0.0.1', port, timeout: 50 });
  late.on('timeout', function () { this.destroy(new Error('too late')); });
  expect((await once(late, 'error'))[0].message).toBe('too late');
  server.closeAllConnections();
  await new Promise<unknown>((done) => server.close(done));
  expect(seen).toEqual({ server: true, response: true, listening: true, request: true, answer: true, end: true });
});

test('a listener is called on what it listens to: both ends of a connection', async () => {
  const server = listen(function (socket) {
    socket.once('data', function (data) { this.end(`${this === socket} ${data}`); });
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const socket = connect((server.address() as AddressInfo).port, '127.0.0.1', function () { this.write('hello'); });
  let said = '';
  socket.on('data', function (data) { said += `${this === socket} ${data}`; });
  await once(socket, 'close');
  server.close();
  expect(said).toBe('true true hello');
});

test('a listener is called on what it listens to: a program that was started', async () => {
  const program = spawn('node', ['-e', 'process.stdin.once("data", (data) => { console.log(`got ${data}`); process.exit(3); })']);
  let said = '';
  program.stdout.on('data', function (data) { said += `${this === program.stdout} ${data}`; });
  program.on('spawn', function () { this.stdin.write('word'); });
  const code = await new Promise((done) => program.on('close', function (code) { done([this === program, this.exitCode, code]); }));
  expect([code, said]).toEqual([[true, 3, 3], 'true got word\n']);
});

test('the same function is called on each of two, and an arrow keeps what is around it', () => {
  const heard: unknown[] = [];
  const [one, two] = [new EventEmitter(), new EventEmitter()];
  function hear(this: EventEmitter, word: string) { heard.push(this === one ? 'one' : this === two ? 'two' : 'nobody', word); }
  const around = { word: 'around', listen() { one.on('arrow', () => heard.push(this.word)); } };
  around.listen();
  one.on('said', hear);
  two.once('said', hear);
  one.emit('said', 'a');
  two.emit('said', 'b');
  one.emit('arrow');
  expect(heard).toEqual(['one', 'a', 'two', 'b', 'around']);
});

test('what a function keeps on its stream is there the next time', async () => {
  const sink = new Writable({
    write(this: Writable & { all?: string }, chunk, _encoding, done) {
      this.all = `${this.all ?? ''}${chunk};`;
      done();
    },
  }) as Writable & { all?: string };
  sink.write('a');
  sink.end('b');
  await once(sink, 'finish');
  expect(sink.all).toBe('a;b;');
});

test('a timer is what its function is called on', async () => {
  let rounds = 0;
  await new Promise<void>((done) => {
    setInterval(function (this: NodeJS.Timeout) {
      rounds += 1;
      if (rounds < 3) return;
      clearInterval(this);
      done();
    }, 1);
  });
  await new Promise((done) => setTimeout(done, 20));
  const late = await new Promise((done) => { const timer = setTimeout(function (this: NodeJS.Timeout) { done(this === timer); }, 1); });
  const tick = await new Promise((done) => process.nextTick(function (this: unknown) { done(this); }));
  expect([rounds, late, tick]).toEqual([3, true, undefined]);
});

test('a page and its context are what their listeners are called on', async ({ page, context }) => {
  const seen: boolean[] = [];
  page.on('console', function (this: unknown) { seen.push(this === page); });
  context.once('page', function (this: unknown) { seen.push(this === context); });
  await Promise.all([page.waitForEvent('console'), page.evaluate(() => console.log('word'))]);
  await Promise.all([context.waitForEvent('page'), context.newPage()]);
  expect(seen).toEqual([true, true]);
});
