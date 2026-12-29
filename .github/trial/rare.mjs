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
for (const share of [0, 1, 3]) {
  const burners = Array.from({ length: share * availableParallelism() }, () => spawn(process.execPath, ['-e', 'for (;;);']));
  for (const test of TESTS) {
    const end = Date.now() + 60_000;
    let ran = 0, failed = 0;
    const resets = [];
    await Promise.all(Array.from({ length: 4 }, async () => {
      while (Date.now() < end) {
        const { code, said } = await run(test);
        ran++;
        resets.push([...said.matchAll(/reset (\d+) ms: clean/g)].map(([, ms]) => Number(ms)));
        if (code && ++failed <= 2) console.log(`--- ${test}, load ${share}\n${said.slice(-2000)}`);
      }
    }));
    console.log(`=== load ${share}: ${failed} of ${ran} failed, ${test}`);
    if (test === TESTS[0]) for (const nth of [0, 1, 2, 3, 4]) {
      const took = resets.map((all) => all[nth]).filter((ms) => ms !== undefined).sort((a, b) => a - b);
      console.log(`    reset ${nth + 1}: median ${took[took.length >> 1]} ms, longest ${took.at(-1)} ms, ${took.length} finished`);
    }
  }
  for (const burner of burners) burner.kill();
}
