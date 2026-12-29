// The two tests that failed once each, on a machine with more to do than it can: does a slow machine alone make them fail?
import { spawn } from 'node:child_process';
import { availableParallelism } from 'node:os';
const TESTS = ['a_page_cannot_refuse_to_be_reset', 'a_key_that_moves_the_caret_waits_until_what_was_typed_is_drawn'];
const run = (test) => new Promise((resolve) => {
  const child = spawn('cargo', ['test', '--locked', '-q', '-p', 'everytest-chromium', '--test', 'drives_a_page', '--', '--exact', test, '--nocapture']);
  let said = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => (said += data));
  child.on('close', (code) => resolve({ code, said }));
});
const answered = {};
const carets = {};
for (const share of [0, 1]) {
  const burners = Array.from({ length: share * availableParallelism() }, () => spawn(process.execPath, ['-e', 'for (;;);']));
  for (const test of TESTS) {
    const end = Date.now() + 60_000;
    let ran = 0, failed = 0;
    await Promise.all(Array.from({ length: 4 }, async () => {
      while (Date.now() < end) {
        const { code, said } = await run(test);
        ran++;
        for (const [, ms, name] of said.matchAll(/reset (\d+) ms: (answered \w+|clean|blank)/g)) ((answered[share] ??= {})[name] ??= []).push(Number(ms));
        for (const [, at, up] of said.matchAll(/caret (.+), gave up: (.+)/g)) {
          const key = `load ${share}: caret ${at}, ${up.includes('after') ? 'gave up waiting' : 'was drawn'}`;
          carets[key] = (carets[key] ?? 0) + 1;
        }
        if (code && ++failed <= 2) console.log(`--- ${test}, load ${share}\n${said.slice(-2000)}`);
      }
    }));
    console.log(`=== load ${share}: ${failed} of ${ran} failed, ${test}`);
  }
  for (const burner of burners) burner.kill();
}
for (const [share, names] of Object.entries(answered)) for (const [name, took] of Object.entries(names)) {
  took.sort((a, b) => a - b);
  console.log(`=== load ${share}, ${name}: ${took.length} times, median ${took[took.length >> 1]} ms, longest ${took.at(-1)} ms since the reset began`);
}
for (const [what, count] of Object.entries(carets)) console.log(`=== ${what}: ${count}`);
