// Starts every plugin of an unpacked archive and waits for its answer to the first message: `start-programs.mjs <folder>`.
import { spawn } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const folder = process.argv[2];
const HELLO = `${JSON.stringify({ id: 1, method: 'hello', params: { protocol: 1 } })}\n`;

async function start(file) {
  const name = file.replace(/^everytest-|\.exe$/g, '');
  const plugin = spawn(join(folder, file), { stdio: ['pipe', 'pipe', 'inherit'] });
  const late = setTimeout(() => plugin.kill('SIGKILL'), 20_000);
  const ended = new Promise((resolve) => plugin.on('exit', (code, signal) => resolve(signal ?? code)).on('error', resolve));
  plugin.stdin.on('error', () => {}).write(HELLO);
  let result;
  for await (const line of createInterface(plugin.stdout)) {
    const message = JSON.parse(line);
    if (message.id !== 1) continue;
    result = message.result;
    plugin.stdin.end();
  }
  const end = await ended;
  clearTimeout(late);
  // A connection to a machine has no actions, but says what it is.
  const offers = [...(result?.kinds ?? []), ...(result?.actions ?? []).map((action) => action.name)];
  if (result?.name !== name || result.protocol !== 1 || !offers.length) throw new Error(`${file} answers ${JSON.stringify(result)}, and ends with ${end}`);
  if (end !== 0) throw new Error(`${file} ends with ${end}`);
  console.log(`${file} ${result.version}: ${result.kinds?.join(', ') ?? `${result.actions.length} actions`}`);
}

const files = readdirSync(folder).filter((file) => file.startsWith('everytest-'));
if (!files.length) throw new Error(`there are no plugins in ${folder}`);
await Promise.all(files.map(start));
