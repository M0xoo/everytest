// Runs one test over and over, four at a time, beside `load` busy processes for each core.
import { spawn } from 'node:child_process';
import { availableParallelism } from 'node:os';
const [test, load, seconds] = process.argv.slice(2);
const burners = Array.from({ length: load * availableParallelism() }, () => spawn(process.execPath, ['-e', 'for (;;);']));
const end = Date.now() + seconds * 1000;
const said = {};
let ran = 0, failed = 0;
await Promise.all(Array.from({ length: 4 }, async () => {
  while (Date.now() < end) {
    const child = spawn('cargo', ['test', '--locked', '-q', '-p', 'everytest-chromium', '--test', 'drives_a_page', '--', '--exact', test]);
    let out = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => (out += data));
    const code = await new Promise((resolve) => child.on('close', resolve));
    ran++;
    if (!code) continue;
    failed++;
    const why = out.match(/panicked at[^\n]*\n([\s\S]*?)note:/)?.[1].replace(/\s+/g, ' ') ?? out.slice(-600);
    said[why] = (said[why] ?? 0) + 1;
  }
}));
for (const burner of burners) burner.kill();
console.log(`=== load ${load}: ${failed} of ${ran} failed, ${test}`);
for (const [why, count] of Object.entries(said)) console.log(`=== ${count} x ${why}`);
