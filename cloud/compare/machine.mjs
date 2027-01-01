// What the time goes to until a machine of the cloud runs a program. Prints milliseconds and nothing of the addresses.
import { randomBytes } from 'node:crypto';

const { EVERYTEST_SERVER: server, EVERYTEST_PROJECT: project, ACTIONS_ID_TOKEN_REQUEST_URL: proof, ACTIONS_ID_TOKEN_REQUEST_TOKEN: bearer } = process.env;
const pause = (time) => new Promise((done) => setTimeout(done, time));
let key;
async function ask(method, path, body) {
  const answer = await fetch(`${server}/v1${path}`, {
    method,
    headers: { 'content-type': 'application/json', 'user-agent': 'everytest/0.0.1', ...(key && { authorization: `Bearer ${key}` }) },
    body: body && JSON.stringify(body),
  });
  if (!answer.ok) throw new Error(`${method} ${path.replace(/r_[\w-]+/, '…')}: ${answer.status}`);
  return answer.json();
}

const all = {};
for (let round = 0; round < Number(process.argv[2] ?? 6); round++) {
  let since = performance.now();
  const begun = since;
  const note = (name, from = since) => {
    since = performance.now();
    (all[name] ??= []).push(since - from);
  };
  key = undefined;
  const { value: token } = await (await fetch(`${proof}&audience=${encodeURIComponent(server)}`, { headers: { authorization: `Bearer ${bearer}` } })).json();
  note("GitHub's proof");
  key = (await ask('POST', '/jobs', { token, project })).key;
  note('a key for it');
  const { id } = await ask('POST', '/runs', { id: randomBytes(8).toString('hex'), branch: 'cloud-compare', machines: 1 });
  note('the run begins');
  try {
    while ((await ask('POST', `/runs/${id}/events?from=0`)).state !== 'running') await pause(50);
    note('it has a machine');
    let there;
    while (!(there = await ask('POST', `/runs/${id}/reach`)).is_on) await pause(50);
    note('the machine is on');
    const socket = new WebSocket(there.reach.url.replace(/^http/, 'ws'), { headers: there.reach.headers });
    socket.binaryType = 'arraybuffer';
    await new Promise((done, failed) => {
      socket.onopen = done;
      socket.onerror = () => failed(new Error('the door does not open'));
    });
    note('its door is open');
    const said = new Promise((done) => (socket.onmessage = ({ data }) => typeof data !== 'string' && done()));
    socket.send(JSON.stringify({ command: 'echo here' }));
    await said;
    note('a program answers');
    note('all', begun);
    socket.close();
  } finally {
    await ask('POST', `/runs/${id}/stop`);
  }
}
for (const [name, times] of Object.entries(all)) {
  times.sort((a, b) => a - b);
  const median = (times[(times.length - 1) >> 1] + times[times.length >> 1]) / 2;
  console.log(`MACHINE ${name}: ${median.toFixed(0)} ms (${times[0].toFixed(0)} to ${times.at(-1).toFixed(0)}), ${times.length} rounds`);
}
