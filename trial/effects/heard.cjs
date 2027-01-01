// Loaded into a project's own server: writes down what each request asked for and what it was answered, once the answer is out.
const { appendFileSync } = require('node:fs');
const { createHash } = require('node:crypto');
const { Server } = require('node:http');

const TOLD = ['cookie', 'accept-language', 'content-type', 'next-action', 'rsc', 'next-router-prefetch', 'next-router-segment-prefetch', 'next-router-state-tree', 'next-url', 'sec-fetch-dest', 'sec-fetch-mode'];
const file = process.env.SEEN_FILE;
if (file) {
  const { emit } = Server.prototype;
  let count = 0;
  Server.prototype.emit = function (event, request, response, ...more) {
    if (event === 'request') {
      const number = count++;
      const at = Date.now();
      const body = [];
      const { push } = request;
      request.push = function (chunk, ...rest) {
        if (chunk) body.push(Buffer.from(chunk));
        return push.call(this, chunk, ...rest);
      };
      response.once('close', () => {
        const sent = Buffer.concat(body);
        const text = sent.toString();
        appendFileSync(file, `${JSON.stringify({
          number,
          at,
          method: request.method,
          url: request.url,
          headers: Object.fromEntries(TOLD.filter((name) => request.headers[name] !== undefined).map((name) => [name, request.headers[name]])),
          body: sent.length > 2000 || text.includes('\ufffd') ? createHash('sha256').update(sent).digest('hex') : text,
          status: response.statusCode,
          location: response.getHeader('location'),
          cookies: [response.getHeader('set-cookie') ?? []].flat().map((cookie) => cookie.replace(/; expires=[^;]*/i, '')),
          isWhole: response.writableFinished,
        })}\n`);
      });
    }
    return emit.call(this, event, request, response, ...more);
  };
}
