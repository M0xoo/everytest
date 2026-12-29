import fs from 'node:fs';
import { test, expect } from 'everytest';

// The build that is tested. The one that runs this file is another, which is known to work.
const everytest = process.env.EVERYTEST_UNDER_TEST;

const VIDEOS = { browser: 'video/webm', terminal: 'image/gif' };

/** Runs the inner tests of `kind`, and answers what the build says about each. */
async function check(terminal, info, kind: string, use: string) {
  if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the build to test');
  const config = info.outputPath('inner.config.ts');
  const report = info.outputPath('report.json');
  fs.mkdirSync(info.outputDir, { recursive: true });
  fs.writeFileSync(config, `export default { testDir: '${process.cwd()}/inner', expect: { timeout: 500 }, use: ${use} };`);
  const ran = await terminal.exec([everytest, 'check', '--config', config, '--output', info.outputPath('made'), '--reporter=list,json', `${kind}.spec.ts`], {
    env: { PLAYWRIGHT_JSON_OUTPUT_FILE: report },
  });
  const [file] = JSON.parse(fs.readFileSync(report, 'utf8')).suites;
  const result = (title: string) => file.specs.find((spec) => spec.title === title).tests[0].results[0];
  return { ran, passes: result('passes'), fails: result('fails') };
}

const kinds = (result) => result.attachments.map(({ name, contentType }) => `${name} ${contentType}`).sort();

/** Has a browser decode a file, which only works if it is what it says. */
async function decode(page, { path, contentType }) {
  const source = `data:${contentType};base64,${fs.readFileSync(path, 'base64')}`;
  // Browsers only decode single pictures of an animation for pages they trust.
  await page.route('https://evidence.test/', (route) => route.fulfill({ contentType: 'text/html', body: '' }));
  await page.goto('https://evidence.test/');
  return await page.evaluate(async ({ source, contentType }) => {
    // The last picture: videos begin with the empty screen there is before a test does anything.
    let shown;
    const canvas = document.createElement('canvas');
    if (contentType.startsWith('video/')) {
      shown = document.createElement('video');
      const happens = (name) => new Promise((resolve, reject) => {
        shown.addEventListener(name, resolve);
        shown.addEventListener('error', () => reject(new Error('it cannot be decoded')));
      });
      const loaded = happens('loadeddata');
      shown.src = source;
      await loaded;
      const sought = happens('seeked');
      shown.currentTime = shown.duration;
      await sought;
      [canvas.width, canvas.height] = [shown.videoWidth, shown.videoHeight];
    } else {
      const decoder = new ImageDecoder({ type: contentType, data: await (await fetch(source)).arrayBuffer() });
      await Promise.all([decoder.completed, decoder.tracks.ready]);
      shown = (await decoder.decode({ frameIndex: decoder.tracks.selectedTrack.frameCount - 1 })).image;
      [canvas.width, canvas.height] = [shown.displayWidth, shown.displayHeight];
    }
    const context = canvas.getContext('2d')!;
    context.drawImage(shown, 0, 0);
    // On a busy computer there is nothing to draw yet right after `seeked`, and no event that always says when there is.
    while (contentType.startsWith('video/') && context.getImageData(0, 0, 1, 1).data[3] === 0) {
      await new Promise(requestAnimationFrame);
      context.drawImage(shown, 0, 0);
    }
    const pixels = new Uint32Array(context.getImageData(0, 0, canvas.width, canvas.height).data.buffer);
    const middle = [...context.getImageData(canvas.width / 2, canvas.height / 2, 1, 1).data];
    return { width: canvas.width, height: canvas.height, colors: new Set(pixels).size, middle, seconds: shown.duration };
  }, { source, contentType });
}

for (const kind of ['browser', 'terminal']) {
  test.describe(kind, () => {
    test('a failure has its picture and its video', async ({ terminal, page }, info) => {
      const { ran, passes, fails } = await check(terminal, info, kind, "{ screenshot: 'only-on-failure', video: 'retain-on-failure' }");
      expect(ran.exitCode).toBe(1);
      expect(ran.stdout).toContain('1 failed, 1 passed');
      expect(fails.status).toBe('failed');
      expect(kinds(fails)).toEqual(['screenshot image/png', `video ${VIDEOS[kind]}`]);
      for (const made of fails.attachments) {
        const seen = await decode(page, made);
        expect(seen.width).toBeGreaterThan(300);
        expect(seen.height).toBeGreaterThan(200);
        expect(seen.colors).toBeGreaterThan(3);
      }
      expect(passes.status).toBe('passed');
      expect(passes.attachments).toEqual([]);
    });

    test('every test has them when they are on', async ({ terminal, page }, info) => {
      const { passes, fails } = await check(terminal, info, kind, "{ screenshot: 'on', video: 'on' }");
      for (const result of [passes, fails]) {
        expect(kinds(result)).toEqual(['screenshot image/png', `video ${VIDEOS[kind]}`]);
        for (const made of result.attachments) expect((await decode(page, made)).colors).toBeGreaterThan(3);
      }
    });

    test('there is nothing when they are off', async ({ terminal }, info) => {
      const { ran, fails } = await check(terminal, info, kind, '{}');
      expect(ran.exitCode).toBe(1);
      expect(fails.attachments).toEqual([]);
      expect(fs.existsSync(info.outputPath('made'))).toBe(false);
    });
  });
}

test('the video of a page ends with the last thing it showed', async ({ terminal, page }, info) => {
  // Without a picture at the end, which would have the browser draw first.
  const { passes } = await check(terminal, info, 'browser', "{ video: 'on' }");
  const { middle } = await decode(page, passes.attachments[0]);
  expect(middle[0]).toBeGreaterThan(200);
  expect(middle[1]).toBeLessThan(60);
});

// A test that takes a second to get to where it fails, and what is wrong in it.
const KEPT = {
  browser: {
    source: (rest: string) => `import { test, expect } from 'everytest';
test('waits', async ({ page }) => {
  await page.setContent('<body style="background: linear-gradient(gold, teal)"><h1>Broken</h1><button onclick="this.textContent = \\'Clicked\\'">Click</button>');
  await page.waitForTimeout(1200);
  await page.getByRole('button').click();
  ${rest}
});
`,
    fails: "await expect(page.getByText('Fine')).toBeVisible();",
    failsLater: "await page.waitForTimeout(1200); await expect(page.getByText('Later')).toBeVisible();",
    videos: ['video.webm', 'video.webm'],
    traces: ['test.trace', '0-trace.trace'],
  },
  terminal: {
    source: (rest: string) => `import { test, expect } from 'everytest';
test('waits', async ({ terminal }) => {
  await terminal.run("printf '\\\\033[31mbroken\\\\033[0m'; sleep 1.2; printf ' twice'; cat");
  await expect(terminal.getByText('twice')).toBeVisible({ timeout: 5000 });
  await terminal.submit('more');
  ${rest}
});
`,
    fails: "await expect(terminal.getByText('fine')).toBeVisible();",
    failsLater: "await terminal.submit('and more'); await expect(terminal.getByText('later')).toBeVisible();",
    videos: ['video.gif', 'video-1.gif'],
    traces: ['test.trace'],
  },
};

for (const kind of ['browser', 'terminal']) {
  test(`${kind}: a test that waits to be carried on has left its evidence`, async ({ terminal, page }, info) => {
    if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the build to test');
    const { source, fails, failsLater, videos, traces } = KEPT[kind];
    const spec = info.outputPath('kept.spec.ts');
    const config = info.outputPath('inner.config.ts');
    fs.mkdirSync(info.outputDir, { recursive: true });
    const use = "{ screenshot: 'only-on-failure', video: 'retain-on-failure', trace: 'retain-on-failure' }";
    fs.writeFileSync(config, `export default { testDir: '.', expect: { timeout: 500 }, use: ${use} };`);
    // Tests only wait outside of CI, and in a session of their own nobody else ends them. Its socket needs a short path.
    const cache = fs.mkdtempSync('/tmp/everytest-');
    const env = { XDG_CACHE_HOME: cache };
    const run = (...args: string[]) => terminal.exec(['env', '-u', 'CI', everytest, ...args], { env });
    const check = () => run('check', '--config', config, '--output', info.outputPath('made'));
    const left = (name: string) => info.outputPath('made', 'kept-waits', name);
    const look = async (video: string) => {
      const picture = await decode(page, { path: left('test-failed-1.png'), contentType: 'image/png' });
      expect(picture.colors).toBeGreaterThan(3);
      const film = await decode(page, { path: left(video), contentType: VIDEOS[kind] });
      expect(film.colors).toBeGreaterThan(3);
      const trace = fs.readFileSync(left('trace.zip'), 'base64');
      const named = await page.evaluate(({ trace, traces }) => traces.filter((name) => atob(trace).includes(name)), { trace, traces });
      expect(named).toEqual(traces);
      return film;
    };

    try {
      fs.writeFileSync(spec, source(fails));
      const first = await check();
      expect(first.stdout).toContain('It waits where it stopped');
      const before = await look(videos[0]);

      fs.writeFileSync(spec, source(failsLater));
      const second = await check();
      expect(second.stdout).toContain('Carried on');
      const after = await look(videos[1]);
      // The video of a page goes on, and that of a program begins again.
      if (kind === 'browser') expect(after.seconds).toBeGreaterThan(before.seconds + 1);
    } finally {
      await run('stop');
      fs.rmSync(cache, { recursive: true });
    }
  });
}
