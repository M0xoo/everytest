// Stands between an app and its server and writes down every request that changes something: what a test did, seen by neither tool.
// It can also make the server wrong, which a good test notices.
import { createServer, request as ask } from 'node:http';

/** Ids and times are new in every run, and so is what is made up: what stays the same is which fields came. */
const shapeOf = (text, type = '') => {
  if (!text) return null;
  if (!type.includes('json')) return 'other';
  const { operationName, variables, ...fields } = JSON.parse(text);
  return operationName ? [operationName, Object.keys(variables ?? {}).sort()] : Object.keys(fields).sort();
};
const plain = (path) => path.replace(/\?.*/, '').replace(/\/[\w-]{8,}(?=\/|$)/g, (part) => (/\d|[A-Z].*[a-z]|[a-z].*[A-Z]/.test(part.slice(1)) && !/^\/[a-z]+[A-Z][a-z]+$/.test(part) ? '/*' : part));

/** `faults`: [does it concern this request?, what to answer instead]. */
export const stand = async ({ port, server, faults = [] }) => {
  const seen = [];
  const busy = [];
  const state = { isWrong: false, wait: 0 };
  const between = createServer(async (request, response) => {
    const began = Date.now();
    response.on('close', () => busy.push([began, Date.now()]));
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks);
    const { method, url, headers } = request;
    const answer = (status) => {
      if (!['GET', 'HEAD', 'OPTIONS'].includes(method)) seen.push([method, plain(url), shapeOf(body.toString(), headers['content-type']), status]);
    };
    if (state.wait && url === '/testData/seed') await new Promise((done) => setTimeout(done, state.wait));
    const fault = state.isWrong && faults.find(([concerns]) => concerns(method, url, body.toString()));
    if (fault) {
      const [, status, text] = fault;
      answer(status);
      const cors = headers.origin ? { 'access-control-allow-origin': headers.origin, 'access-control-allow-credentials': 'true' } : {};
      return response.writeHead(status, { 'content-type': 'application/json', ...cors }).end(text);
    }
    const passed = ask({ host: '127.0.0.1', port: server, method, path: url, headers }, (reply) => {
      answer(reply.statusCode);
      response.writeHead(reply.statusCode, reply.rawHeaders);
      reply.pipe(response);
    });
    passed.on('error', () => response.destroy());
    passed.end(body);
  });
  await new Promise((resolve) => between.listen(port, resolve));
  return { state, take: () => seen.splice(0), busy: () => busy.splice(0), close: () => between.close() };
};
