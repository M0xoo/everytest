// Stands in for the MicroVMs of AWS Lambda. Its machines are folders, as those of machines.mjs are, and door.mjs is their address.
// usage: node lambda.mjs <folder> <address of DynamoDB>, to which goes whatever is not for Lambda
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { home } from './machines.mjs';

const [folder, dynamodb] = process.argv.slice(2);
const on = join(folder, 'on/lambda');
mkdirSync(on, { recursive: true });
/** The machines by their id, and the ids by what they were asked for with. */
const machines = new Map();
const asked = new Map();
const no = (status, message) => ({ status, body: { message } });

function run({ clientToken, imageIdentifier, imageVersion, maximumDurationInSeconds, ingressNetworkConnectors }) {
  if (asked.has(clientToken)) return { status: 200, body: machines.get(asked.get(clientToken)) };
  if (existsSync(join(folder, 'broken'))) return no(402, 'there are too many machines');
  if (!imageIdentifier.endsWith(':microvm-image:tests')) return no(404, 'there is no such image');
  if (imageVersion && imageVersion !== '2.0') return no(404, `there is no version ${imageVersion}`);
  if (!ingressNetworkConnectors[0].endsWith(':HTTP_INGRESS')) return no(400, 'nobody would get in');
  const name = clientToken.split('/')[1];
  const microvmId = `microvm-${randomBytes(4).toString('hex')}`;
  const { url } = JSON.parse(readFileSync(join(folder, 'door.json'), 'utf8'));
  machines.set(microvmId, { microvmId, name, endpoint: `${url}/${name}`, state: 'PENDING' });
  asked.set(clientToken, microvmId);
  writeFileSync(join(on, name), '');
  appendFileSync(join(folder, 'machines.log'), `start ${name} ${maximumDurationInSeconds / 60}\n`);
  setTimeout(() => end(machines.get(microvmId), 'over'), maximumDurationInSeconds * 1000);
  return { status: 200, body: { ...machines.get(microvmId) } };
}

function end(machine, why) {
  if (machine.state === 'TERMINATED') return;
  machine.state = 'TERMINATED';
  if (existsSync(join(folder, `${machine.name}.home`))) spawnSync('pkill', ['-9', '-f', home(folder, machine.name)]);
  rmSync(join(on, machine.name));
  appendFileSync(join(folder, 'machines.log'), `${why} ${machine.name}\n`);
}

function answer(method, [id, action], body) {
  if (!id) return run(body);
  const machine = machines.get(id);
  if (!machine) return no(404, 'there is no such machine');
  if (method === 'DELETE') {
    end(machine, 'stop');
    return { status: 200 };
  }
  if (action === 'auth-token') {
    if (machine.state === 'TERMINATED') return no(409, 'the machine has ended');
    if (body.allowedPorts[0].port !== 8080) return no(400, 'that is not the door');
    return { status: 200, body: { authToken: { 'X-aws-proxy-auth': JSON.parse(readFileSync(join(folder, 'door.json'), 'utf8')).token } } };
  }
  if (machine.state === 'PENDING') machine.state = 'RUNNING';
  return { status: 200, body: machine };
}

createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const body = Buffer.concat(parts);
  const path = request.url.split('/').slice(1);
  if (path[0] !== '2025-09-09') {
    const { host, connection, 'content-length': length, 'transfer-encoding': encoding, ...headers } = request.headers;
    const passed = await fetch(dynamodb + request.url, { method: request.method, headers, body });
    return response.writeHead(passed.status, { 'content-type': 'application/x-amz-json-1.0' }).end(Buffer.from(await passed.arrayBuffer()));
  }
  const isSigned = request.headers.authorization?.includes('/lambda/aws4_request');
  const said = isSigned ? answer(request.method, path.slice(2), body.length ? JSON.parse(body) : undefined) : no(403, 'who are you?');
  // As when a server stops, or the network does, before the answer is there.
  if (existsSync(join(folder, 'mute')) && request.method === 'POST' && !path[2]) return response.writeHead(500).end();
  response.writeHead(said.status, { 'content-type': 'application/json' }).end(JSON.stringify(said.body ?? {}));
}).listen(0, '127.0.0.1', function () {
  console.log(`listening on http://127.0.0.1:${this.address().port}`);
});
