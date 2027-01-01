// What GitHub and npm would answer, from the archives in target/dist: `server.mjs <port>`. For trying a release before there
// is one. Under /cut, downloads stop half-way.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, join } from 'node:path';

const dist = process.env.EVERYTEST_DIST ?? join(import.meta.dirname, '../../target/dist');
const port = Number(process.argv[2]);

/** The npm package, in the form a registry describes it. */
function described() {
  const versions = {};
  if (!existsSync(join(dist, 'npm'))) return { name: 'everytest', versions };
  const folder = join(dist, 'npm');
  for (const file of readdirSync(folder).filter((name) => name.endsWith('.tgz'))) {
    const path = join(folder, file);
    const manifest = JSON.parse(execFileSync('tar', ['-xzOf', file, 'package/package.json'], { cwd: folder, encoding: 'utf8' }));
    const integrity = `sha512-${createHash('sha512').update(readFileSync(path)).digest('base64')}`;
    versions[manifest.version] = { ...manifest, dist: { tarball: `http://localhost:${port}/everytest/-/${file}`, integrity } };
  }
  const latest = Object.keys(versions).find((version) => versions[version].bin);
  // Yarn and pnpm do not install what is only a day old.
  const time = Object.fromEntries(Object.keys(versions).map((version) => [version, '2026-01-01T00:00:00.000Z']));
  return { name: 'everytest', 'dist-tags': { latest }, versions, time };
}

createServer((request, response) => {
  const { hostname, pathname } = new URL(request.url, 'http://localhost');
  // Asked as a proxy, it lets only ada there.
  const ada = `Basic ${Buffer.from('ada:p@ss').toString('base64')}`;
  if (hostname === 'closed.test' && request.headers['proxy-authorization'] !== ada) {
    return response.writeHead(407, { 'proxy-authenticate': 'Basic realm="acme"' }).end();
  }
  const path = decodeURIComponent(pathname);
  if (path === '/everytest') {
    response.setHeader('content-type', 'application/json');
    return response.end(JSON.stringify(described()));
  }
  if (path === '/install.ps1') {
    response.setHeader('content-type', 'application/octet-stream');
    return response.end(readFileSync(join(import.meta.dirname, '../..', path)));
  }
  const cut = path.startsWith('/cut/');
  const file = join(dist, path.startsWith('/everytest/-/') ? 'npm' : '', basename(path));
  const known = /^(\/cut)?\/(latest\/download|download\/(?:v[^/]+|preview)|everytest\/-)\/[^/]+$/.test(path) && existsSync(file);
  if (!known) return response.writeHead(404).end();
  if (path === '/download/preview/SHA256SUMS') response.write('# This is a preview of commit 1234abcd of today.\n');
  const bytes = readFileSync(file);
  response.end(cut && file.endsWith('.gz') ? bytes.subarray(0, bytes.length / 2) : bytes);
}).listen(port);
