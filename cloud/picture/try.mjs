// Tries the picture on this computer, as AWS starts it, before it goes there.
// usage: node try.mjs <picture of docker>
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';

const docker = (...given) => execFileSync('docker', given, { encoding: 'utf8' }).trim();
// In a network of its own names are looked up on loopback, as on AWS: the closed network lets no other lookup out.
const network = docker('network', 'create', `picture-${process.pid}`);
const id = docker('run', '--detach', '--cap-add=NET_ADMIN', `--network=${network}`, '--publish=127.0.0.1::8080', '--publish=127.0.0.1::9000', process.argv[2]);
const at = (port) => docker('port', id, String(port)).split('\n')[0];
const hook = (name) => fetch(`http://${at(9000)}/${name}`, { method: 'POST' }).then(({ status }) => status, () => 0);

async function until(what, seconds, is) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await new Promise((ready) => setTimeout(ready, 200))) if (await is()) return;
  throw new Error(`${what}: not within ${seconds} s`);
}

/** What a program on the machine writes, and how it ends. */
function run(command, input = []) {
  return new Promise((done, failed) => {
    const socket = new WebSocket(`ws://${at(8080)}`);
    socket.binaryType = 'arraybuffer';
    const parts = [];
    let said = '';
    socket.onerror = () => failed(new Error('the door does not open'));
    socket.onclose = () => failed(new Error(`"${command}" was cut off: ${said}`));
    socket.onopen = () => {
      socket.send(JSON.stringify({ command }));
      for (const bytes of input) socket.send(bytes);
    };
    socket.onmessage = ({ data }) => {
      if (typeof data !== 'string') return parts.push(Buffer.from(data));
      const message = JSON.parse(data);
      said += message.said ?? '';
      if (message.ended) done({ ...message.ended, out: Buffer.concat(parts), said });
    };
  });
}
const text = async (command) => {
  const { code, out, said } = await run(command);
  assert.equal(code, 0, `${command}: ${said}${out}`);
  return out.toString().trim();
};

try {
  await until('the door', 30, async () => (await hook('ready')) === 200);
  await until('a test in the picture', 120, async () => {
    const status = await hook('validate');
    assert.notEqual(status, 500, 'the test in the picture fails');
    return status === 200;
  });
  assert.equal(await hook('run'), 200, 'the network cannot be closed');

  assert.equal(await text('id -u'), '1001');
  assert.equal(await text('env | grep -c AWS_ || true'), '0');
  assert.equal((await run('echo no >&2; exit 7')).code, 7);
  const bytes = Buffer.alloc(5 << 20, 'everytest');
  const back = await run(`head -c ${bytes.length}`, [bytes.subarray(0, 1 << 20), bytes.subarray(1 << 20)]);
  assert.ok(back.out.equals(bytes), 'bytes do not come back as they went');

  await text('curl -fsS -o /dev/null https://nodejs.org');
  for (const inside of ['http://169.254.169.254', 'http://172.17.0.1', 'http://10.0.0.1', 'telnet://github.com:22']) {
    // 7: there is no way there.
    assert.equal((await run(`curl -sS --max-time 5 ${inside} </dev/null`)).code, 7, `${inside} can be reached`);
  }
  assert.match(await text('cd first && everytest check --no-session'), /1 passed/);
  console.log('the picture works');
} catch (error) {
  console.error(docker('logs', id));
  throw error;
} finally {
  docker('rm', '--force', id);
  docker('network', 'rm', network);
}
