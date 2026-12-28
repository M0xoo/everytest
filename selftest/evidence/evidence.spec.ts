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
    const pixels = new Uint32Array(context.getImageData(0, 0, canvas.width, canvas.height).data.buffer);
    return { width: canvas.width, height: canvas.height, colors: new Set(pixels).size };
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
