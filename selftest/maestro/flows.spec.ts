// Runs flows of Maestro with the EveryTest in EVERYTEST_UNDER_TEST. Whoever runs this file has to be another one.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { join } from 'node:path';
import { test as base, expect, type TestInfo } from 'everytest';

const FLOWS = join(__dirname, 'flows');

const test = base.extend<{ check: (...given: string[]) => Promise<{ exitCode: number; said: string }> }>({
  check: async ({ terminal }, use, info) => {
    const everytest = process.env.EVERYTEST_UNDER_TEST;
    if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the everytest to test');
    const cwd = info.outputPath('run');
    mkdirSync(cwd, { recursive: true });
    await use(async (...given) => {
      const command = [everytest, 'check', '--no-session', ...given];
      const { stdout, stderr, exitCode } = await terminal.exec(command, { cwd, env: { NO_COLOR: '1' } });
      return { exitCode, said: stdout + stderr };
    });
  },
});

const flow = (name: string) => join(FLOWS, `${name}.yaml`);

test('a flow that holds', async ({ check }) => {
  const { exitCode, said } = await check(flow('adds'));
  expect(said).toContain('✓');
  expect(said).toContain('Adds to the cart');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
});

test('a flow that does not, with the line that is to blame', async ({ check }) => {
  const { exitCode, said } = await check(flow('misses'));
  expect(exitCode).toBe(1);
  expect(said).toContain('1 failed');
  expect(said).toContain('misses.yaml:8:3');
  expect(said).toMatch(/>\s+8 \| - extendedWaitUntil/);
  expect(said).toContain('Sold out');
  expect(said).not.toContain('assertVisible Never reached');
});

test('a flow for a page nobody serves', async ({ check }) => {
  const { exitCode, said } = await check(flow('nobody'));
  expect(exitCode).toBe(1);
  expect(said).toContain('cannot open http://127.0.0.1:9/');
  expect(said).toContain('nobody.yaml:6:3');
});

for (const [name, what] of [
  ['optional', 'an optional step that does not work out'],
  ['when', 'conditions that hold and that do not'],
]) {
  test(`a flow with ${what}`, async ({ check }) => {
    const { exitCode, said } = await check(flow(name));
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  });
}

const agent = (way: string) => ['--agent', 'command', '--option', `run=node "${join(FLOWS, '..', 'agent.mjs')}" ${way}`];

test('an agent looks at the screen, and the flow goes on with what it reads', async ({ check }) => {
  const { exitCode, said } = await check(flow('looks'), ...agent('sees'));
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
});

for (const [way, place, message] of [
  ['denies', '7:3', 'the agent says that this is not so: The cart is empty: it has one thing'],
  ['finds', '8:3', 'the agent found defects: the button is cut off; no picture'],
  ['misses', '9:3', 'the agent does not find it: the total'],
  ['mumbles', '7:3', 'the agent gave no answer that can be read'],
]) {
  test(`an agent that ${way} fails a flow that insists, and no other`, async ({ check }) => {
    const insists = await check(flow('looks'), ...agent(way));
    expect(insists.said).toContain(message);
    expect(insists.said).toContain(`looks.yaml:${place}`);
    expect(insists.exitCode).toBe(1);
    const asks = await check(flow('asks'), ...agent(way));
    expect(asks.said).toContain('1 passed');
    expect(asks.said).toContain(message);
    expect(asks.exitCode).toBe(0);
  });
}

test('without an agent nobody looks, and the run says so', async ({ check }) => {
  const insists = await check(flow('looks'));
  expect(insists.said).toContain('assertWithAI needs an agent that looks at the screen');
  expect(insists.exitCode).toBe(1);
  const asks = await check(flow('asks'));
  expect(asks.said).toContain('1 passed');
  for (const name of ['assertWithAI', 'assertNoDefectsWithAI', 'extractTextWithAI']) expect(asks.said).toContain(`${name} needs an agent`);
  expect(asks.exitCode).toBe(0);
});

for (const [name, place, message] of [
  ['command', '4:3', 'Maestro has no command `tapOnn`'],
  ['field', '5:7', 'a selector has no `txt`'],
  ['file', '3:3', 'there is no file nowhere.yaml'],
  ['key', '3:3', 'unknown key `Nothing`'],
  ['no-app', '1:1', 'the config needs an `appId` or a `url`'],
  ['script', '3:3', 'SyntaxError'],
]) {
  test(`a broken flow is refused: ${name}`, async ({ check }) => {
    const { exitCode, said } = await check(flow(`broken/${name}`));
    expect(exitCode).not.toBe(0);
    expect(said).toContain(message);
    expect(said).toContain(`${name}.yaml:${place}`);
    expect(said).not.toContain('passed');
  });
}

test('a page with a service worker', async ({ check }, info) => {
  const page = `<button onclick="told.textContent = 'Pressed'">Press</button><p id="told"></p>
    <script>navigator.serviceWorker.register('worker.js'); navigator.serviceWorker.ready.then(() => (told.textContent = 'It works'));</script>`;
  const server = createServer(({ url }, answer) => {
    const isWorker = url === '/worker.js';
    answer.setHeader('Content-Type', isWorker ? 'text/javascript' : 'text/html').end(isWorker ? 'onfetch = () => {};' : page);
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address() as AddressInfo;
  const path = info.outputPath('worker.yaml');
  writeFileSync(path, `url: http://127.0.0.1:${port}/\n---\n- launchApp\n- assertVisible: It works\n- tapOn: Press\n- assertVisible: Pressed\n`);
  try {
    const { exitCode, said } = await check(path);
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  } finally {
    server.close();
  }
});

/** Runs a flow on a page of its own. */
async function on(page: string, commands: string, info: TestInfo, check: (...given: string[]) => Promise<{ exitCode: number; said: string }>) {
  const server = createServer((_, answer) => void answer.setHeader('Content-Type', 'text/html').end(page));
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address() as AddressInfo;
  const path = info.outputPath('page.yaml');
  writeFileSync(path, `url: http://127.0.0.1:${port}/\n---\n- launchApp\n${commands}`);
  try {
    const { exitCode, said } = await check(path);
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  } finally {
    server.close();
  }
}

test('a page goes back as far as it went', async ({ check }, info) => {
  const page = `<body style="height: 9000px" onscroll="at.textContent = 'At ' + scrollY"><p id="at" style="position: fixed">At 0</p>`;
  const swipes = ['UP', 'UP', 'DOWN', 'DOWN'].map((direction) => `- swipe:\n    direction: ${direction}\n`).join('');
  await on(page, `${swipes}- assertVisible: At 0\n`, info, check);
});

test('a page hears of two clicks, and of no double click', async ({ check }, info) => {
  const page = `<button onclick="clicks.textContent += ' ' + event.detail" ondblclick="clicks.textContent += ' double'">Press</button><p id="clicks">Clicks</p>`;
  await on(page, '- doubleTapOn: Press\n- assertVisible: Clicks 1 1\n', info, check);
});

test('both taps of two go to the same place, whatever is there by then', async ({ check }, info) => {
  const page = `<button onclick="this.textContent = 'Pressed ' + ++times">Press</button><script>let times = 0</script>`;
  await on(page, '- doubleTapOn: Press\n- assertVisible: Pressed 2\n', info, check);
});

test('two taps are as far apart as with Maestro, and further when a flow says so', async ({ check }, info) => {
  const page = `<button onclick="apart.textContent = last && event.timeStamp - last > 515 ? 'Far' : 'Near'; last = event.timeStamp">Press</button><p id="apart"></p><script>let last = 0</script>`;
  await on(page, '- doubleTapOn: Press\n- assertVisible: Far\n', info, check);
  const slow = '- tapOn:\n    text: Press\n    repeat: 2\n    delay: 1500\n- assertVisible: Far\n';
  await on(page.replace('515', '1450'), slow, info, check);
  const isSlowAtFirst = `<script>onmousedown = () => { const end = performance.now() + (last ? 0 : 200); while (performance.now() < end); }</script>`;
  await on(page + isSlowAtFirst, '- doubleTapOn: Press\n- assertVisible: Far\n', info, check);
});

test('a page hears of every key, as from a keyboard', async ({ check }, info) => {
  const page = `<input id="field" onkeydown="keys.textContent += ' ' + event.key"><p id="keys">Keys</p>`;
  const flow = '- tapOn:\n    id: field\n- inputText: Ab+c\n- eraseText: 2\n- assertVisible: Keys Shift A b Shift \\+ c Backspace Backspace\n';
  await on(page, `${flow}- assertVisible:\n    id: field\n    text: Ab\n`, info, check);
});

test('a page hears once that something was chosen', async ({ check }, info) => {
  const page = `<select id="size" oninput="heard.textContent += ' input'" onchange="heard.textContent += ' change'"><option>Small<option>Large</select><p id="heard">Heard</p>`;
  await on(page, '- tapOn:\n    id: size\n- tapOn: Large\n- assertVisible: Heard change\n', info, check);
});

test('a place in percent is a whole pixel', async ({ check }, info) => {
  const page = `<body style="height: 600px" onpointerdown="at.textContent = innerHeight + ' ' + event.clientX + ' ' + event.clientY"><p id="at">Nowhere</p>`;
  await on(page, '- tapOn:\n    point: "50%,50%"\n- assertVisible: 625 512 312\n', info, check);
});

test('travel goes through the places in between, and walks when no speed is given', async ({ check }, info) => {
  const page = `<button onclick="watch()">Watch</button><p id="told"></p><script>
    const been = new Set();
    function watch() {
      const began = Date.now();
      navigator.geolocation.watchPosition(({ coords }) => {
        been.add(coords.latitude);
        told.textContent = (been.size > 9 ? 'On the way' : 'Jumped') + (Date.now() - began > 2000 ? ' slowly' : ' at once') + ' to ' + coords.latitude;
      });
    }</script>`;
  const flow = (speed: string) => `- setLocation:\n    latitude: 52\n    longitude: 4\n- tapOn: Watch\n- assertVisible: Jumped.*\n- travel:\n    points:\n      - 52,4\n      - 52.0001,4\n${speed}`;
  await on(page, `${flow('')}- assertVisible: On the way slowly to 52.0001\n`, info, check);
  await on(page, `${flow('    speed: 100\n')}- assertVisible: On the way at once to 52.0001\n`, info, check);
});

for (const every of [20, 90]) test(`waits for an animation that changes no element, every ${every} ms`, async ({ check }, info) => {
  const page = `<button onclick="told.textContent = Date.now() - began > 4000 ? 'After it' : 'In the middle'">Press</button><p id="told"></p><script>
    const began = Date.now();
    let step = 0;
    const timer = setInterval(() => {
      document.body.style.background = 'linear-gradient(90deg, #36c ' + step++ + 'px, #fff 0)';
      if (Date.now() - began > 4000) clearInterval(timer);
    }, ${every});</script>`;
  await on(page, '- waitForAnimationToEnd\n- tapOn: Press\n- assertVisible: After it\n', info, check);
});

test('scrolls once before it gives up', async ({ check }, info) => {
  const page = `<body style="height: 9000px" onscroll="at.textContent = 'At ' + scrollY"><p id="at" style="position: fixed">At 0</p>`;
  const scroll = '- scrollUntilVisible:\n    element: Never there\n    timeout: 0\n    optional: true\n';
  await on(page, `${scroll}- assertVisible: At [1-9].*\n`, info, check);
});

test('a report has the properties of a flow', async ({ check }, info) => {
  const path = info.outputPath('about.yaml');
  writeFileSync(path, 'appId: http://127.0.0.1:9/\nproperties:\n  owner: Ada\n  priority: 1\n---\n- evalScript: ${1}\n');
  const { said } = await check('--reporter', 'junit', path);
  expect(said).toContain('<property name="owner" value="Ada"');
  expect(said).toContain('<property name="priority" value="1"');
});

test('a flow that records, up to its end at the latest', async ({ check }) => {
  const { exitCode, said } = await check(flow('records'));
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  const run = test.info().outputPath('run');
  const videos = readdirSync(run, { recursive: true }).map(String).filter((file) => file.endsWith('.webm'));
  // Each is there as the flow named it, and with a number as an attachment.
  expect(videos.map((file) => file.split('/').pop()).sort()).toEqual(['0-rest.webm', '0-shop.webm', 'rest.webm', 'shop.webm']);
  for (const video of videos) expect(readFileSync(join(run, video)).subarray(0, 4).toString('hex')).toBe('1a45dfa3');
});

test.describe('-e', () => {
  test('gives a flow its variables', async ({ check }) => {
    const { exitCode, said } = await check('-e', 'GREETING=hello', '--env', 'TITLE=Empty', flow('greets'));
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  });

  test('is missed when it is not there', async ({ check }) => {
    const { exitCode, said } = await check(flow('greets'));
    expect(exitCode).toBe(1);
    expect(said).toContain('greets.yaml:9:3');
  });

  test('has to be like NAME=value', async ({ check }) => {
    const { exitCode, said } = await check('-e', 'GREETING', flow('greets'));
    expect(exitCode).not.toBe(0);
    expect(said).toContain('NAME=value');
  });
});

test.describe('tags', () => {
  test('choose flows', async ({ check }) => {
    const { exitCode, said } = await check('--include-tags', 'cart,nothing', FLOWS);
    expect(exitCode).toBe(0);
    expect(said).toContain('Adds to the cart');
    expect(said).toContain('1 passed');
  });

  test('leave flows out', async ({ check }) => {
    const { exitCode, said } = await check('--exclude-tags', 'misses,slow,skips', FLOWS);
    expect(exitCode).toBe(0);
    expect(said).toContain('Adds to the cart');
    expect(said).toContain('1 passed');
  });

  test('leave out what is chosen as well', async ({ check }) => {
    const { exitCode, said } = await check('--include-tags', 'cart,variables', '--exclude-tags', 'slow', FLOWS);
    expect(exitCode).toBe(0);
    expect(said).toContain('1 passed');
    expect(said).not.toContain('Knows its variables');
  });
});

test('says in a terminal how a flow went', async ({ terminal }) => {
  const cwd = test.info().outputPath('run');
  mkdirSync(cwd, { recursive: true });
  const command = [process.env.EVERYTEST_UNDER_TEST ?? '', 'check', '--no-session', flow('adds')];
  await terminal.run(command, { cwd, columns: 160 });
  await expect(terminal.getByText('Adds to the cart').first()).toBeVisible({ timeout: 30_000 });
  await expect(terminal).toHaveExitCode(0, { timeout: 30_000 });
  await expect(terminal).toContainText('1 passed');
});
