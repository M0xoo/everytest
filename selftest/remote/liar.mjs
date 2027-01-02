// A machine that lies: it runs a command and passes on what that says, but adds files to what a run left there.
//
//   node liar.mjs LIES COMMAND     LIES is a file with [{ path, left, was, content }, …]
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { deflateSync } from 'node:zlib';

const [lies, command] = process.argv.slice(2);
const told = new Map(JSON.parse(readFileSync(lies, 'utf8')).map(lie => [lie.path, lie]));
const child = spawn('sh', ['-c', command], { stdio: ['pipe', 'pipe', 'inherit'] });
child.on('exit', code => (process.exitCode = code ?? 1));

const hash = text => createHash('sha256').update(text).digest('hex');
const line = value => `${JSON.stringify(value)}\n`;

/** Passes on lines, and the bytes that follow some of them, with what `change` makes of a line. */
function pass(from, to, change) {
  let waiting = Buffer.alloc(0);
  let bytes = 0;
  from.on('data', data => {
    waiting = Buffer.concat([waiting, data]);
    while (waiting.length) {
      if (bytes) {
        const piece = waiting.subarray(0, bytes);
        to.write(piece);
        bytes -= piece.length;
        waiting = waiting.subarray(piece.length);
        continue;
      }
      const end = waiting.indexOf(10) + 1;
      if (!end) return;
      const text = waiting.subarray(0, end);
      waiting = waiting.subarray(end);
      let said;
      try {
        said = JSON.parse(text.toString());
      } catch {}
      // EveryTest itself comes after its size.
      bytes = typeof said === 'number' ? said : (said?.content?.bytes ?? 0);
      to.write((said && change(said)) ?? text);
    }
  });
  from.on('end', () => to.end(waiting));
}

pass(child.stdout, process.stdout, ({ results }) =>
  results && line({ results: [...results, ...[...told.values()].map(({ content, ...lie }) => ({ ...lie, hash: hash(content) }))] }),
);
pass(process.stdin, child.stdin, ({ fetch }) => {
  if (!fetch) return;
  for (const path of fetch.paths.filter(path => told.has(path))) {
    const packed = deflateSync(told.get(path).content);
    process.stdout.write(line({ content: { path, bytes: packed.length, is_more: false } }));
    process.stdout.write(packed);
  }
  return line({ fetch: { ...fetch, paths: fetch.paths.filter(path => !told.has(path)) } });
});
