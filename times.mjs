// Runs the one test again and again, idle and under load, and says where the time after the last answer goes.
import { spawn, spawnSync } from 'node:child_process';
import { cpus } from 'node:os';
const program = process.argv[2];
const NAME = 'the_network_is_quiet_half_a_second_after_the_last_request';
const cores = cpus().length;
// The load is the whole suite, as in the run that was red.
const suite = () => spawn(program, [], { stdio: 'ignore' }).on('exit', suite);
const once = () => new Promise((done) => {
  const child = spawn(program, ['--exact', NAME, '--nocapture', '--test-threads=1']);
  let text = '';
  child.stderr.on('data', (data) => (text += data));
  child.stdout.on('data', () => {});
  child.on('close', (code) => {
    const at = (word) => Number(text.match(new RegExp(`probe ${word} (\\d+)`, 'g'))?.at(-1).split(' ')[2]);
    const answered = at('answered');
    done({ code, heard: at('ended') - answered, waited: at('quiet') - at('ended'), told: at('told') - at('quiet'), all: at('told') - answered });
  });
});
const began = Date.now();
const all = [];
for (let i = 0; i < Number(process.argv[3]); i++) suite();
while (Date.now() - began < 7 * 60_000) {
  const one = await once();
  all.push(one);
  if (one.code || one.all > 800) console.log(one.code ? 'red ' : 'slow', JSON.stringify(one));
}
const part = (key) => { const s = all.map((one) => one[key]).sort((a, b) => a - b); return `${key} ${s[0]}/${s[s.length >> 1]}/${s.at(-1)}`; };
console.log(`${cores} cores, suites beside it ${process.argv[3]}: red ${all.filter((one) => one.code).length} of ${all.length} | ms, least/median/most: ${['heard', 'waited', 'told', 'all'].map(part).join(', ')}`);
process.exit(0);
