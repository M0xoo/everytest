import { spawn, spawnSync } from 'node:child_process';
import { appendFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync } from 'node:fs';
const [everytest, variants] = process.argv.slice(2);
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
const CDP_LOG = `${process.cwd()}/cdp.log`;
const CORES = '/tmp/cores';
const skip = (...methods) => ({ SKIP: methods.join(',') });
const runs = [
  {},
  skip('Page.setFontFamilies'),
  skip('Page.addScriptToEvaluateOnNewDocument'),
  skip('Emulation.setFocusEmulationEnabled'),
  skip('Page.setLifecycleEventsEnabled'),
  skip('Target.setAutoAttach'),
  skip('Log.enable', 'Inspector.enable'),
  { DELAY: '30' },
];
const burners = Array.from({ length: 6 }, () => spawn(process.execPath, ['-e', 'for(;;);']));
for (const env of variants.split(',').map((at) => runs[at])) {
  for (const file of [GONE, CDP_LOG]) rmSync(file, { force: true });
  const { stdout } = spawnSync(everytest, ['check', '--no-session', '--reporter=list', 'crash.spec.ts'], { encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, EFFECTS: `${process.cwd()}/example/effects`, GONE, CDP_LOG, ...env } });
  const gone = existsSync(GONE) ? readFileSync(GONE, 'utf8').trim().split('\n').length : 0;
  const late = stdout.split('STEP').length - 1;
  say(`${JSON.stringify(env)}: ${stdout.trim().split('\n').at(-1).trim()} | crashed ${gone} | did not start ${late}`);
  const lines = stdout.split('\n');
  lines.forEach((line, at) => line.includes('STEP') && console.log(lines.slice(at, at + 11).join('\n')));
  if (existsSync(CDP_LOG)) for (const part of readFileSync(CDP_LOG, 'utf8').split('=== ').slice(1, 5)) console.log(`=== ${part.split('\n').slice(0, 1)}\n${part.split('\n').slice(-46).join('\n')}`);
  if (env === runs[0]) {
    burners.forEach((burner) => burner.kill('SIGSTOP'));
    for (const core of readdirSync(CORES).slice(0, 3)) {
      const { stdout, stderr } = spawnSync('gdb', ['-batch', '-ex', 'set print frame-arguments none', '-ex', 'info sharedlibrary electron', '-ex', 'bt 45', '-ex', 'x/i $pc', '-ex', 'info registers', 'node_modules/electron/dist/electron', `${CORES}/${core}`], { encoding: 'utf8', maxBuffer: 1 << 28 });
      console.log(`=== stack of ${core}\n${stdout.split('\n').filter((line) => !line.startsWith('[New LWP')).join('\n')}\n${stderr.split('\n').slice(-5).join('\n')}`);
    }
    burners.forEach((burner) => burner.kill('SIGCONT'));
  }
  for (const core of readdirSync(CORES)) rmSync(`${CORES}/${core}`);
}
burners.forEach((burner) => burner.kill('SIGKILL'));
