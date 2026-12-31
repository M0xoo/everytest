// Stands between an app and its server and writes down every request that changes something: what a test did, seen by neither tool.
// It can also make the server wrong, which a good test notices.
import { createServer, request as ask } from 'node:http';
import { connect } from 'node:net';

/** Ids and times are new in every run, and so is what is made up: what stays the same is which fields came. */
const shapeOf = (text, type = '') => {
  if (!text) return null;
  if (!type.includes('json')) return 'other';
  const { operationName, variables, ...fields } = JSON.parse(text);
  return operationName ? [operationName, Object.keys(variables ?? {}).sort()] : Object.keys(fields).sort();
};
const plain = (path) => path.replace(/\?.*/, '').replace(/\/[\w-]{8,}(?=\/|$)/g, (part) => (/\d|[A-Z].*[a-z]|[a-z].*[A-Z]/.test(part.slice(1)) && !/^\/[a-z]+[A-Z][a-z]+$/.test(part) ? '/*' : part));

/** `faults`: [does it concern this request?, what to answer instead]. */
export const stand = async ({ port, server, slow, faults = [] }) => {
  const seen = [];
  const busy = [];
  /** `script` goes into every page, before what is there. */
  const state = { isWrong: false, wait: 0, waited: 0, script: '' };
  const between = createServer(async (request, response) => {
    const began = Date.now();
    response.on('close', () => busy.push([began, Date.now()]));
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks);
    const { method, url } = request;
    const headers = { ...request.headers };
    const answer = (status) => {
      if (!['GET', 'HEAD', 'OPTIONS'].includes(method)) seen.push([method, plain(url), shapeOf(body.toString(), headers['content-type']), status]);
    };
    if (state.wait && slow(method, url)) {
      state.waited++;
      await new Promise((done) => setTimeout(done, state.wait));
    }
    const fault = state.isWrong && faults.find(([concerns]) => concerns(method, url, body.toString()));
    if (fault) {
      const [, status, text] = fault;
      answer(status);
      const cors = headers.origin ? { 'access-control-allow-origin': headers.origin, 'access-control-allow-credentials': 'true' } : {};
      return response.writeHead(status, { 'content-type': 'application/json', ...cors }).end(text);
    }
    // A page with a script in it has to come whole, and as text.
    if (state.script) for (const name of ['accept-encoding', 'if-none-match', 'if-modified-since']) delete headers[name];
    const passed = ask({ host: '127.0.0.1', port: server, method, path: url, headers }, async (reply) => {
      answer(reply.statusCode);
      if (!state.script || !/^text\/html/.test(reply.headers['content-type'] ?? '')) {
        response.writeHead(reply.statusCode, reply.rawHeaders);
        return reply.pipe(response);
      }
      const parts = [];
      for await (const part of reply) parts.push(part);
      const { 'content-length': _, 'transfer-encoding': __, etag: ___, ...kept } = reply.headers;
      response.writeHead(reply.statusCode, kept).end(Buffer.concat(parts).toString().replace('<head>', () => `<head>${state.script}`));
    });
    passed.on('error', () => response.destroy());
    passed.end(body);
  });
  // Web sockets pass as they are.
  between.on('upgrade', ({ method, url, rawHeaders }, socket, head) => {
    const other = connect(server, '127.0.0.1', () => {
      const lines = rawHeaders.flatMap((name, index) => (index % 2 ? [] : [`${name}: ${rawHeaders[index + 1]}`]));
      other.write(`${method} ${url} HTTP/1.1\r\n${lines.join('\r\n')}\r\n\r\n`);
      other.write(head);
      socket.pipe(other).pipe(socket);
    });
    for (const [one, second] of [[socket, other], [other, socket]]) one.on('error', () => second.destroy());
  });
  await new Promise((resolve) => between.listen(port, resolve));
  return { state, take: () => seen.splice(0), busy: () => busy.splice(0), close: () => between.close() };
};
