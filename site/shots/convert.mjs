// usage: node site/shots/convert.mjs <folder with PNG files>
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const LARGEST = 260_000;
const folder = process.argv[2];
const files = readdirSync(folder).filter((name) => /^(studio|profiler|teams)-[a-z]+(-phone)?-(light|dark)\.png$/.test(name));
if (!files.length) throw new Error(`${folder} has no picture named like studio-stopped-light.png`);
for (const name of files) {
  const from = join(folder, name), to = join(import.meta.dirname, name.replace('.png', '.webp'));
  const head = readFileSync(from).subarray(16, 24);
  // The pages of a team are higher on a phone: only the top of them is shown.
  const isHigh = name.startsWith('teams-') && name.includes('-phone-');
  const size = `${head.readUInt32BE(0)} × ${head.readUInt32BE(4)}`, wanted = isHigh ? '780 × 1400' : name.includes('-phone-') ? '780 × 1040' : '2560 × 1600';
  if (size !== wanted) throw new Error(`${name} is ${size}, and has to be ${wanted}`);
  execFileSync('cwebp', ['-quiet', '-q', '82', '-m', '6', '-sharp_yuv', '-metadata', 'none', ...(isHigh ? ['-crop', '0', '0', '780', '1040'] : []), from, '-o', to]);
  const { size: bytes } = statSync(to);
  if (bytes > LARGEST) throw new Error(`${to} has ${bytes} bytes, more than ${LARGEST}`);
  console.log(`${name.replace('.png', '.webp')} ${Math.round(bytes / 1000)} kB`);
}
