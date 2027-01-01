// The test of a quiet network, N times beside two whole suites.
import { spawn, spawnSync } from 'node:child_process';
const [program, count] = process.argv.slice(2);
const args = ['--exact', 'the_network_is_quiet_half_a_second_after_the_last_request', '--test-threads=1'];
const from = Date.now();
spawnSync(program, args);
console.log(`alone ${Date.now() - from} ms`);
const suite = () => spawn(program, [], { stdio: 'ignore' }).on('exit', suite);
suite(); suite();
let red = 0;
for (let i = 0; i < Number(count); i++) {
  const text = await new Promise((done) => {
    const child = spawn(program, args);
    let text = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => (text += data));
    child.on('close', (code) => done(code ? text : ''));
  });
  if (text) { red++; console.log('red', text.match(/^[\d.]+m?s$/m)?.[0] ?? text); }
}
console.log(`red ${red} of ${count}`);
process.exit(0);
