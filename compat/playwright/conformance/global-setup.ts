import { rmSync, writeFileSync } from 'node:fs';

export default function setup() {
  process.env.FROM_GLOBAL_SETUP = 'yes';
  const state = `${__dirname}/.state`;
  rmSync(state, { force: true });
  return () => writeFileSync(state, `torn down by the process that set up: ${process.env.FROM_GLOBAL_SETUP}`);
}
