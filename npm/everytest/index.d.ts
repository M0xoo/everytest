import {
  Expect as PlaywrightExpect,
  PlaywrightTestArgs,
  PlaywrightTestConfig,
  PlaywrightTestOptions,
  PlaywrightWorkerArgs,
  PlaywrightWorkerOptions,
  TestType,
} from './types/test';
import { Android, AndroidOptions, App, AppChecks, Ios, IosOptions, Terminal, TerminalChecks, TerminalOptions, TerminalPart } from './plugins';

export * from './types/test';
export * from './plugins';

/** What plugins give to a test. A plugin of your own is added with `declare module 'everytest' { interface Plugins { … } }`. */
export interface Plugins {
  terminal: Terminal;
  android: Android;
  ios: Ios;
}

export interface PluginOptions {
  terminalOptions: TerminalOptions;
  androidOptions: AndroidOptions;
  iosOptions: IosOptions;
}

export type TestArgs = PlaywrightTestArgs & PlaywrightTestOptions & Plugins & PluginOptions;
export type WorkerArgs = PlaywrightWorkerArgs & PlaywrightWorkerOptions;

export const test: TestType<TestArgs, WorkerArgs>;
export default test;

/** Something of type `any` is for the expectations of Playwright. */
type Known<T> = 0 extends 1 & T ? never : T;
type Told = string | { message?: string };

type ExpectPlugins = {
  <T extends TerminalPart>(actual: Known<T>, messageOrOptions?: Told): TerminalChecks;
  <T extends App>(actual: Known<T>, messageOrOptions?: Told): AppChecks;
};

export type Expect<More = {}> = ExpectPlugins & { soft: ExpectPlugins } & PlaywrightExpect<More>;

export const expect: Expect;

export type Config<T = {}, W = {}> = PlaywrightTestConfig<Partial<PluginOptions> & T, W>;

export function defineConfig<T = {}, W = {}>(config: Config<T, W>, ...configs: Config<T, W>[]): Config<T, W>;
