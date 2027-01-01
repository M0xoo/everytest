// What the docs and the skill say, and the EveryTest in EVERYTEST_UNDER_TEST that it has to be true of.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, freePort, test as base } from '../project';

export const ROOT = join(__dirname, '../..');
export const read = (file: string) => readFileSync(join(ROOT, file), 'utf8');

export const SKILL = 'skills/everytest/SKILL.md';
export const FEATURES = JSON.parse(read('site/src/features.json'));
const isShown = (page: string) => FEATURES[read(`site/docs/${page}.md`).match(/^feature: (.+)$/m)?.[1]!] ?? true;
export const PAGES: string[] = JSON.parse(read('site/docs/order.json')).flatMap((group) => group.pages).filter(isShown);
export const FILES = [...PAGES.map((page) => `site/docs/${page}.md`), SKILL];
export const CATALOG = JSON.parse(read('site/plugins/catalog.json')).plugins;

export type Block = { file: string; line: number; lang: string; name: string; code: string };

/** The code in a file, in the order it is there. */
export function blocks(file: string): Block[] {
  const text = read(file);
  return [...text.matchAll(/^```(\w+)(?: (\S+))?\n([^]*?)^```$/gm)].map((found) => ({
    file,
    line: text.slice(0, found.index).split('\n').length,
    lang: found[1],
    name: found[2] ?? '',
    code: found[3],
  }));
}

/** What a run printed, without what is different every time. */
export const steady = (text: string) =>
  text.replace(/\b\d+(\.\d+)?m?s\b/g, 'TIME').replace(/(localhost|127\.0\.0\.1):\d+/g, 'localhost:3000').replace(/^ +/gm, '');

type Ran = { exitCode: number; said: string };
type Shop = {
  folder: string;
  port: string;
  /** Writes a file. The docs say 3000 where a server listens, and that port may be taken. */
  write(name: string, text: string): void;
  check(...given: string[]): Promise<Ran>;
  run(command: string[], more?: { env?: Record<string, string>; input?: string }): Promise<Ran & { stdout: string }>;
};

export const test = base.extend<{ shop: Shop }>({
  /** A project with the app that the examples test. */
  shop: async ({ project, terminal }, use) => {
    project.copy(join(__dirname, 'shop'));
    const port = String(await freePort());
    const run = async (command: string[], { env = {}, input = '' } = {}) => {
      const settings = { cwd: project.directory, env: { ...project.env, PORT: port, ...env }, input };
      const { stdout, stderr, exitCode } = await terminal.exec(command, settings);
      return { exitCode, stdout, said: stdout + stderr };
    };
    await use({
      folder: project.directory,
      port,
      write: (name, text) => project.write({ [name]: text.replaceAll('3000', port) }),
      check: (...given) => run([everytest, 'check', ...given]),
      run: ([program, ...given], more) => run([program === 'everytest' ? everytest : program, ...given], more),
    });
  },
});
export { expect } from 'everytest';
