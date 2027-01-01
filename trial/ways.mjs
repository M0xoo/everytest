// What one question to Postgres takes on four ways out of a container. The same small program passes the bytes on each time.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import net from 'node:net';
const docker = (...given) => execFileSync('docker', given, { encoding: 'utf8' }).trim();
const dir = '/tmp/ways'; mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/ask.mjs`, `import pg from 'pg';
const client = new pg.Client({ connectionString: process.argv[2] }); await client.connect();
const times = [];
for (let n = 0; n < 3000; n++) { const began = performance.now(); await client.query('select * from generate_series(1, 20) where generate_series > $1', [n % 3]); times.push(performance.now() - began); }
times.sort((a, b) => a - b); console.log(times[1500].toFixed(3), times[2850].toFixed(3)); await client.end();`);
writeFileSync(`${dir}/stdio.mjs`, `import net from 'node:net';
net.createServer((socket) => { socket.setNoDelay(); socket.on('data', (data) => process.stdout.write(data)); process.stdin.on('data', (data) => socket.write(data)); }).listen(7001, '127.0.0.1');`);
writeFileSync(`${dir}/unix.mjs`, `import net from 'node:net';
net.createServer((socket) => { socket.setNoDelay(); const there = net.connect('/ways/host.sock'); socket.pipe(there).pipe(socket); socket.on('error', () => {}); there.on('error', () => {}); }).listen(7002, '127.0.0.1');`);
docker('run', '-d', '--rm', '--name', 'ways-db', '-p', '127.0.0.1:5544:5432', '-e', 'POSTGRES_PASSWORD=word', 'postgres:17');
await new Promise((done) => setTimeout(done, 8000));
const address = docker('inspect', 'ways-db', '--format', '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}');
docker('run', '-d', '--rm', '--name', 'ways-box', '-v', `${dir}:/ways`, '-w', '/ways', 'node:24-trixie-slim', 'sleep', 'infinity');
docker('exec', 'ways-box', 'npm', 'install', '--silent', 'pg');
// It lives in the network of the box, so nothing is passed on.
docker('run', '-d', '--rm', '--name', 'ways-inside', '--network', 'container:ways-box', '-e', 'POSTGRES_PASSWORD=word', 'postgres:17', '-c', 'port=5433');
// The way of EveryTest itself.
const shop = '/tmp/ways-shop'; mkdirSync(shop, { recursive: true }); execFileSync('git', ['init', '-q', shop]);
const files = {
  'ask.mjs': readFileSync(`${dir}/ask.mjs`, 'utf8'), 'package.json': '{ "name": "ways", "private": true }', 'everytest.config.ts': 'export default {};',
  'a.spec.ts': "import { test } from 'everytest'; import { execFileSync } from 'node:child_process'; test('asks', () => { console.log('ASKED', execFileSync('node', ['ask.mjs', process.env.DB], { encoding: 'utf8' })); });",
  'everytest.yml': 'sandbox:\n  machine: { plugin: container, image: "node:24-trixie-slim" }\n  services: { db: { postgres: 17 } }\n  setup:\n    - run: npm install --silent pg\n      when: [package.json]\n  env: { DB: "{db.url}" }\n',
};
for (const [name, text] of Object.entries(files)) writeFileSync(`${shop}/${name}`, text);
const everytest = () => { const { stdout, stderr } = spawnSync(process.argv[2], ['check'], { cwd: shop, encoding: 'utf8' }); return (stdout + stderr).match(/ASKED (.*)/)?.[1] ?? stdout + stderr; };
const database = () => net.connect(5544, '127.0.0.1').setNoDelay();
net.createServer((socket) => { const there = database(); socket.pipe(there).pipe(socket); socket.on('error', () => {}); there.on('error', () => {}); }).listen(`${dir}/host.sock`);
await new Promise((done) => setTimeout(done, 300)); execFileSync('sudo', ['chmod', '777', `${dir}/host.sock`]);
const url = (place) => `postgres://postgres:word@${place}/postgres`;
const unix = spawn('docker', ['exec', 'ways-box', 'node', 'unix.mjs'], { stdio: 'inherit' });
const ask = (place) => new Promise((done) => { const asking = spawn('docker', ['exec', 'ways-box', 'node', 'ask.mjs', url(place)], { stdio: ['ignore', 'pipe', 'inherit'] }); let said = ''; asking.stdout.on('data', (data) => (said += data)); asking.on('exit', () => done(said.trim())); });
for (let round = 0; round < 3; round++) {
  const there = database();
  const stdio = spawn('docker', ['exec', '-i', 'ways-box', 'node', 'stdio.mjs'], { stdio: ['pipe', 'pipe', 'inherit'] });
  stdio.stdout.on('data', (data) => there.write(data)); there.on('data', (data) => stdio.stdin.write(data)); there.on('error', () => {}); stdio.stdin.on('error', () => {});
  await new Promise((done) => setTimeout(done, 1000));
  const host = execFileSync('node', [`${dir}/ask.mjs`, url('127.0.0.1:5544')], { encoding: 'utf8' }).trim();
  console.log('WAYS middle and p95 in ms: network', await ask(`${address}:5432`), '| inside the same network', await ask('127.0.0.1:5433'), '| from the host', host, '| EveryTest today', everytest(), '| through docker exec', await ask('127.0.0.1:7001'), '| through a socket in a shared folder', await ask('127.0.0.1:7002'));
  execFileSync('docker', ['exec', 'ways-box', 'sh', '-c', "for p in /proc/[0-9]*; do grep -q '[s]tdio.mjs' $p/cmdline 2>/dev/null && kill -9 ${p#/proc/}; done; true"], { stdio: 'ignore' });
}
unix.kill(); docker('rm', '-f', 'ways-db', 'ways-inside', 'ways-box'); process.exit();
