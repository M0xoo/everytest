import { spawn, spawnSync } from 'node:child_process';
import { appendFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
const [everytest] = process.argv.slice(2);
const gone = `
app.on('web-contents-created', (_, contents) => contents.on('render-process-gone', (_, why) =>
{
  const { bavail, blocks, bsize } = fs.statfsSync('/dev/shm');
  fs.appendFileSync(process.env.GONE, JSON.stringify([why, contents.getURL().split('/').pop(), '/dev/shm ' + Math.round((100 * (blocks - bavail)) / blocks) + '% of ' + Math.round((blocks * bsize) / 2 ** 20) + ' MB']) + '\\n');
}));
`;
rmSync('example', { recursive: true, force: true });
for (const kind of ['app', 'raw']) {
  cpSync('../../../examples/electron/app', `example/${kind}`, { recursive: true });
  cpSync('effects/page.html', `example/${kind}/effects.html`);
  if (kind === 'app') for (const name of ['main.js', 'preload.js']) appendFileSync(`example/app/${name}`, readFileSync(`effects/${name}`));
  appendFileSync(`example/${kind}/main.js`, gone);
}
mkdirSync('example/effects', { recursive: true });
const GONE = `${process.cwd()}/gone.log`;
const say = (line) => console.log(`::notice::${line}`);
for (const busy of [0, 6]) {
  const burners = Array.from({ length: busy }, () => spawn(process.execPath, ['-e', 'for(;;);']));
  for (const [tool, env] of [['everytest', {}], ['everytest', { RAW: '1' }], ['everytest', { SETTLED: '1' }], ['everytest', { NOSHM: '1' }], ['playwright', { NOSHM: '1' }], ['playwright', {}]]) {
    rmSync(GONE, { force: true });
    const [command, args] = tool === 'everytest' ? [everytest, ['check', '--no-session', '--reporter=list']] : ['node_modules/.bin/playwright', ['test', '--reporter=list']];
    const { stdout } = spawnSync(command, [...args, 'crash.spec.ts'], { encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, EFFECTS: `${process.cwd()}/example/effects`, GONE, ...env } });
    const counts = {};
    if (existsSync(GONE)) for (const line of readFileSync(GONE, 'utf8').trim().split('\n')) counts[line] = (counts[line] ?? 0) + 1;
    say(`${tool} ${JSON.stringify(env)} busy ${busy}: ${stdout.trim().split('\n').slice(-3).join(' ').trim()} | gone ${JSON.stringify(counts)}`);
    console.log(stdout.split('\n').filter((line) => /crashed|Error/.test(line)).slice(0, 5).join('\n'));
  }
  burners.forEach((burner) => burner.kill());
}
