// Runs the one test again and again, idle and under load, and says where the time after the last answer goes.
import { spawn, spawnSync } from 'node:child_process';
import { cpus } from 'node:os';
const program = process.argv[2];
const NAME = 'the_network_is_quiet_half_a_second_after_the_last_request';
const cores = cpus().length;
let on = true;
const next = () => on && spawn(process.execPath, ['-e', 'for(const t=Date.now();Date.now()-t<300;);']).on('exit', next);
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
for (const [name, times] of [['idle', 0], ['starts x2', 2], ['starts x4', 4], ['starts x8', 8]]) {
  on = true;
  for (let i = 0; i < times * cores; i++) next();
  const all = [];
  for (let i = 0; i < 20; i++) all.push(await once());
  on = false;
  await new Promise((r) => setTimeout(r, 1500));
  const part = (key) => { const s = all.map((one) => one[key]).sort((a, b) => a - b); return `${key} ${s[0]}/${s[10]}/${s[19]}`; };
  console.log(`${name}: red ${all.filter((one) => one.code).length} of 20 | ms, least/median/most: ${['heard', 'waited', 'told', 'all'].map(part).join(', ')}`);
  for (const one of all.filter((one) => one.code)) console.log('   red', JSON.stringify(one));
}
process.exit(0);
