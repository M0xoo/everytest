// Loaded into the Node programs of a project: writes down every request that a server among them gets, whoever sends it.
const { appendFileSync } = require('node:fs');
const { Server } = require('node:http');

const file = process.env.REQUESTS_FILE;
const { emit } = Server.prototype;
if (file) {
  Server.prototype.emit = function (event, request, ...more) {
    if (event === 'request' || event === 'upgrade') {
      const { method, url, socket } = request;
      const said = { at: Date.now(), port: socket.localPort, method: event === 'upgrade' ? 'UPGRADE' : method, url };
      appendFileSync(file, `${JSON.stringify(said)}\n`);
    }
    return emit.call(this, event, request, ...more);
  };
}
