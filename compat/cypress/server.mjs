// Tests of components from a server that the project starts itself, in its `devServer` function.
import { EventEmitter } from 'node:events';
import { existsSync } from 'node:fs';
import { createServer, request as ask } from 'node:http';
import { SourceMap } from 'node:module';
import { connect } from 'node:net';
import { dirname, join, resolve } from 'node:path';
import { settledText } from './browser.mjs';
import { BASE, inSlashes, OURS, PAGE } from './components.mjs';

const ROUTE = BASE.slice(0, -1);
const repoOf = (folder) => (existsSync(join(folder, '.git')) ? folder : dirname(folder) === folder ? null : repoOf(dirname(folder)));

export const serveWithTheirs = async (project, specs) => {
  const { root, config, support } = project;
  const events = new EventEmitter();
  const faults = [];
  events.on('dev-server:compile:error', (error) => void faults.push(String(error?.message ?? error)));
  const given = { ...config, supportFile: support ?? false, devServerPublicPathRoute: ROUTE, repoRoot: inSlashes(repoOf(root) ?? root) };
  const started = await config.devServer({ specs: specs.map((spec) => ({ ...spec, name: spec.relative })), cypressConfig: given, devServerEvents: events, config: config.devServerConfig }, config.devServerConfig);
  const { port } = started ?? {};
  if (!port) throw new Error('the `devServer` function in the config has to return the `port` that its server listens on');

  // The page has an address of Cypress's own, so the browser asks here. What it gets is all theirs.
  const scripts = new Map();
  const front = createServer((request, response) => {
    const url = new URL(request.url, 'http://localhost');
    const path = url.pathname === PAGE ? `${ROUTE}/index.html` : request.url;
    const asked = ask({ host: 'localhost', port, method: request.method, path, headers: { ...request.headers, host: `localhost:${port}`, 'accept-encoding': 'identity' } }, (answer) => {
      const isScript = /javascript/.test(answer.headers['content-type'] ?? '');
      if (!isScript && url.pathname !== PAGE) {
        response.writeHead(answer.statusCode, answer.rawHeaders);
        return answer.pipe(response);
      }
      const parts = [];
      answer.on('data', (part) => parts.push(part));
      answer.on('end', () => {
        // The page is in a frame here, and takes itself for the outermost one.
        const text = Buffer.concat(parts).toString('latin1');
        const content = Buffer.from(config.modifyObstructiveCode === false ? text : settledText(text), 'latin1');
        if (isScript) scripts.set(url.pathname, content);
        const { 'content-length': _, 'transfer-encoding': __, ...headers } = answer.headers;
        response.writeHead(answer.statusCode, headers);
        response.end(content);
      });
    });
    asked.on('error', (error) => {
      if (!response.headersSent) response.writeHead(502, { 'content-type': 'text/plain; charset=utf-8' });
      response.end(`The server of \`devServer\` does not answer: ${error.message}`);
    });
    request.pipe(asked);
  });
  front.on('upgrade', (request, socket, head) => {
    const theirs = connect(port, 'localhost', () => {
      const headers = [];
      for (let at = 0; at < request.rawHeaders.length; at += 2) headers.push(`${request.rawHeaders[at]}: ${request.rawHeaders[at + 1]}`);
      theirs.write(`${request.method} ${request.url} HTTP/1.1\r\n${headers.join('\r\n')}\r\n\r\n`);
      theirs.write(head);
      socket.pipe(theirs).pipe(socket);
    });
    theirs.on('error', () => socket.destroy());
    socket.on('error', () => theirs.destroy());
  });
  await new Promise((done, failed) => front.once('error', failed).listen(0, 'localhost', done));

  const maps = new Map();
  /** The map that a script has in itself. */
  const mapOf = (script) => {
    if (!maps.has(script)) {
      const [, text] = /^\/\/[#@] sourceMappingURL=data:application\/json[^,]*;base64,([\w+/=]+)\s*$/m.exec(script.toString('latin1').slice(script.lastIndexOf('sourceMappingURL=') - 4)) ?? [];
      maps.set(script, text ? new SourceMap(JSON.parse(Buffer.from(text, 'base64'))) : null);
    }
    return maps.get(script);
  };
  return {
    origin: `http://localhost:${front.address().port}`,
    given: { page: PAGE, hasNode: false, isTheirs: true },
    base: ROUTE,
    add: async () => {},
    placeOf(stack) {
      for (const [, address, line, column] of String(stack ?? '').matchAll(/https?:\/\/localhost:\d+(\/[^\s?()]+?)(?:\?[^\s:()]*)?:(\d+):(\d+)/g)) {
        const script = scripts.get(address);
        if (!script || address.includes('/node_modules/')) continue;
        const served = join(root, decodeURI(address).replace(BASE, '/'));
        const { originalSource, originalLine, originalColumn } = mapOf(script)?.findEntry(Number(line) - 1, Number(column) - 1) ?? {};
        const source = originalSource?.replace(/^(file|webpack):\/\/\/?(?=\/|[A-Za-z]:)|\?.*$/g, '');
        const file = source === undefined ? served : [resolve(dirname(served), source), resolve(root, source)].find(existsSync);
        if (!file || !existsSync(file) || inSlashes(file).includes('/node_modules/') || inSlashes(file).startsWith(inSlashes(OURS))) continue;
        return source === undefined ? { file: inSlashes(file), line: Number(line), column: Number(column) } : { file: inSlashes(file), line: originalLine + 1, column: originalColumn + 1 };
      }
      return null;
    },
    why: () => faults.at(-1) ?? null,
    async close() {
      front.closeAllConnections();
      await new Promise((done) => front.close(done));
      if (started.close) await new Promise((done) => Promise.resolve(started.close(done)).then(() => started.close.length || done()));
    },
  };
};
