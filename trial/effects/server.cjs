// Loaded into the project's own server: writes down each request that is to change something, and each mail that its mock of the mail service keeps.
const fs = require('node:fs');
const { Server } = require('node:http');

const say = (what) => fs.appendFileSync(process.env.SEEN_FILE, `${JSON.stringify(what)}\n`);
if (process.env.SEEN_FILE) {
  const { emit } = Server.prototype;
  Server.prototype.emit = function (event, request, ...more) {
    if (event === 'request' && !['GET', 'HEAD', 'OPTIONS'].includes(request.method)) say({ request: `${request.method} ${request.url}` });
    return emit.call(this, event, request, ...more);
  };
  const isMail = (path) => /[\\/]fixtures[\\/]email[\\/]/.test(String(path));
  const { writeFile } = fs;
  fs.writeFile = function (path, text, ...more) {
    if (isMail(path)) say({ mail: JSON.parse(String(text)) });
    return writeFile.call(this, path, text, ...more);
  };
  const later = fs.promises.writeFile;
  fs.promises.writeFile = function (path, text, ...more) {
    if (isMail(path)) say({ mail: JSON.parse(String(text)) });
    return later.call(this, path, text, ...more);
  };
}
