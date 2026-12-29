// Each test many times: one after the other, then six at once. What failed is printed, and the share.
import { spawn } from 'node:child_process';
const TESTS = ['a_page_cannot_refuse_to_be_reset', 'a_key_that_moves_the_caret_waits_until_what_was_typed_is_drawn'];
const run = (test) => new Promise((resolve) => {
  const child = spawn('cargo', ['test', '--locked', '-q', '-p', 'everytest-chromium', '--test', 'drives_a_page', '--', '--exact', test, '--nocapture']);
  let said = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => (said += data));
  child.on('close', (code) => resolve({ code, said }));
});
for (const atOnce of [1, 6]) for (const test of TESTS) {
  const end = Date.now() + 75_000;
  let ran = 0, failed = 0;
  await Promise.all(Array.from({ length: atOnce }, async () => {
    while (Date.now() < end) {
      const { code, said } = await run(test);
      ran++;
      if (code && ++failed <= 3) console.log(`--- ${test}, ${atOnce} at once\n${said.slice(-2500)}`);
    }
  }));
  console.log(`=== ${test}, ${atOnce} at once: ${failed} of ${ran} failed`);
}
