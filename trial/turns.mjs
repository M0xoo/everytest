// Builds of EveryTest in turn, on work that is heavy for the processor and on a small suite.
// usage: turns.mjs <folder of builds> <empty work folder> <rounds> <builds> <scenarios>
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync, readdirSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { cpus } from 'node:os';
import { join, resolve } from 'node:path';
if (process.argv[2] === 'serve') {
  const app = process.argv[3], kinds = { html: 'text/html', js: 'text/javascript', css: 'text/css' };
  createServer((asked, answer) => {
    const path = join(app, asked.url === '/' ? 'index.html' : asked.url.split('?')[0]);
    if (!existsSync(path) || !statSync(path).isFile()) { answer.statusCode = 404; return answer.end(); }
    answer.setHeader('content-type', kinds[path.split('.').at(-1)] ?? 'application/octet-stream');
    answer.end(readFileSync(path));
  }).listen(4199, '127.0.0.1', () => console.log('ready'));
} else {
  const [builds, work] = [process.argv[2], process.argv[3]].map((path) => resolve(path));
  const rounds = Number(process.argv[4]), names = process.argv[5].split(','), scenarios = process.argv[6].split(',');
  const suite = resolve(import.meta.dirname, '../bench/todomvc');
  mkdirSync(join(work, 'heavy'), { recursive: true });
  cpSync(join(suite, 'tests'), join(work, 'tests'), { recursive: true });
  writeFileSync(join(work, 'package.json'), '{ "private": true }');
  const config = (dir) => `import { defineConfig, devices } from '@playwright/test';\nexport default defineConfig({ testDir: '${dir}', timeout: 120_000, projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }] });\n`;
  writeFileSync(join(work, 'small.config.ts'), config('./tests'));
  writeFileSync(join(work, 'heavy.config.ts'), config('./heavy'));
  writeFileSync(join(work, 'heavy/pictures.spec.ts'), `import { test, expect } from '@playwright/test';
test('pictures', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 1200 });
  await page.setContent('<body style="margin:0"><canvas id="c" width="1600" height="1200" style="display:block"></canvas>');
  await page.evaluate((other) => {
    const pen = (document.getElementById('c') as HTMLCanvasElement).getContext('2d')!, all = pen.createImageData(1600, 1200);
    let n = 1;
    for (let at = 0; at < all.data.length; at += 4) {
      n = (n * 48271) % 2147483647;
      const changed = other && (at / 4) % 1600 < 400;
      all.data[at] = n & 255; all.data[at + 1] = (n >> 8) & 255; all.data[at + 2] = changed ? 255 - ((n >> 16) & 255) : (n >> 16) & 255; all.data[at + 3] = 255;
    }
    pen.putImageData(all, 0, 0);
  }, process.env.OTHER === '1');
  for (let n = 0; n < 8; n++) await expect(page).toHaveScreenshot('noise.png', { maxDiffPixelRatio: 0.9 });
});
`);
  writeFileSync(join(work, 'heavy/trace.spec.ts'), `import { test, expect } from '@playwright/test';
test.use({ trace: 'on' });
test('trace', async ({ page }) => {
  await page.setContent('<button>more</button><ul></ul>');
  await page.evaluate(() => {
    const list = document.querySelector('ul')!;
    for (let n = 0; n < 3000; n++) list.append(Object.assign(document.createElement('li'), { textContent: 'line ' + n, title: 'title ' + n }));
    document.querySelector('button')!.onclick = () => { list.prepend(Object.assign(document.createElement('li'), { textContent: 'new' })); };
  });
  for (let n = 0; n < 200; n++) await page.getByRole('button', { name: 'more' }).click();
  await expect(page.getByText('new', { exact: true })).toHaveCount(200);
});
`);
  const words = (n) => Array.from({ length: 12 }, (_, k) => `  { id: ${n * 100 + k}, name: 'name ${n} ${k}', on: ${(n + k) % 2 === 0}, tags: ['a${k}', 'b${n}'] as string[] },`).join('\n');
  writeFileSync(join(work, 'heavy/long.spec.ts'), `import { test, expect } from '@playwright/test';\ninterface Row { id: number; name: string; on: boolean; tags: string[] }\n${Array.from({ length: 3000 }, (_, n) => `const rows${n}: Row[] = [\n${words(n)}\n];\ntest('row ${n}', () => { expect(rows${n}.filter((row: Row) => row.on)).toHaveLength(6); expect(rows${n}[0]).toMatchObject({ id: ${n * 100}, tags: ['a0', 'b${n}'] }); });`).join('\n')}\n`);
  const SCENARIOS = {
    pictures: ['heavy.config.ts', 'pictures', '--workers=1'],
    trace: ['heavy.config.ts', 'trace', '--workers=1'],
    long: ['heavy.config.ts', 'long', '--workers=1'],
    small: ['small.config.ts', '--workers=1'],
    many: ['small.config.ts', '--workers=4', '--repeat-each=4'],
  };
  const report = join(work, 'report.json');
  const once = (build, scenario, more = {}, extra = []) => {
    const [file, ...rest] = SCENARIOS[scenario];
    rmSync(report, { force: true });
    const ran = spawnSync('bash', ['-c', 'TIMEFORMAT="took %R %U %S"; time "$@"', 'bash', join(builds, build, 'everytest'), 'check', '--config', file, ...rest, '--retries=0', '--reporter=json', '--no-session', ...extra], {
      cwd: work, encoding: 'utf8', maxBuffer: 1e9, env: { ...process.env, NO_COLOR: '1', LC_ALL: 'C', PLAYWRIGHT_JSON_OUTPUT_NAME: report, PLAYWRIGHT_JSON_OUTPUT_FILE: report, OTHER: '1', ...more },
    });
    const took = /took ([\d.]+) ([\d.]+) ([\d.]+)/.exec(ran.stderr)?.slice(1).map(Number);
    if (ran.status !== 0 || !took || !existsSync(report)) throw new Error(`${build} ${scenario}: ${ran.status}\n${(ran.stdout + ran.stderr).slice(-3000)}`);
    let tests = 0, count = 0;
    const visit = (one) => {
      for (const spec of one.specs ?? []) for (const test of spec.tests) { tests += test.results[0].duration; count++; }
      for (const child of one.suites ?? []) visit(child);
    };
    for (const one of JSON.parse(readFileSync(report, 'utf8')).suites) visit(one);
    return { build, scenario, whole: took[0] * 1000, processor: (took[1] + took[2]) * 1000, tests, count };
  };
  const server = spawn(process.execPath, [import.meta.filename, 'serve', join(suite, 'app')], { stdio: ['ignore', 'pipe', 'inherit'] });
  await new Promise((resume) => server.stdout.once('data', resume));
  try {
    console.log(`${cpus()[0].model}, ${cpus().length} processors\n`);
    if (scenarios.includes('pictures')) once(names[0], 'pictures', { OTHER: '0' }, ['--update-snapshots']);
    for (const scenario of scenarios) once(names[0], scenario);
    const all = [];
    for (let round = 0; round < rounds; round++) {
      for (const scenario of scenarios) for (let at = 0; at < names.length; at++) all.push({ round, ...once(names[(at + round) % names.length], scenario) });
      writeFileSync(join(work, 'turns.json'), JSON.stringify(all));
    }
    const mean = (list) => list.reduce((sum, one) => sum + one, 0) / list.length;
    console.log(`${rounds} rounds, ms; difference from ${names[0]} round by round, with its 95 % range\n\n| work | tests | what | ${names[0]} | ${names.slice(1).join(' | ')} |\n|---|---|---|---|${names.slice(1).map(() => '---|').join('')}`);
    for (const scenario of scenarios) for (const what of ['whole', 'processor', 'tests']) {
      const of = (build) => all.filter((one) => one.build === build && one.scenario === scenario).map((one) => one[what]);
      const base = of(names[0]);
      const cells = names.slice(1).map((build) => {
        const apart = of(build).map((one, at) => one - base[at]), middle = mean(apart);
        const spread = Math.sqrt(apart.reduce((sum, one) => sum + (one - middle) ** 2, 0) / (apart.length - 1));
        return `${middle > 0 ? '+' : ''}${middle.toFixed(0)} ± ${((2.09 * spread) / Math.sqrt(apart.length)).toFixed(0)} (${((100 * middle) / mean(base)).toFixed(1)} %)`;
      });
      console.log(`| ${scenario} | ${all.find((one) => one.scenario === scenario).count} | ${what} | ${mean(base).toFixed(0)} | ${cells.join(' | ')} |`);
    }
  } finally {
    server.kill();
  }
}
