import {
  Expect as PlaywrightExpect,
  PlaywrightTestArgs,
  PlaywrightTestConfig,
  PlaywrightTestOptions,
  PlaywrightWorkerArgs,
  PlaywrightWorkerOptions,
  TestType,
} from './types/test';
import {
  Android,
  AndroidOptions,
  App,
  AppChecks,
  Database,
  DatabaseOptions,
  Desktop,
  DesktopOptions,
  Ios,
  IosOptions,
  Rows,
  RowsChecks,
  Terminal,
  TerminalChecks,
  TerminalOptions,
  TerminalPart,
} from './plugins';

export * from './types/test';
export * from './plugins';

/** What plugins give to a test. A plugin of your own is added with `declare module 'everytest' { interface Plugins { … } }`. */
export interface Plugins {
  terminal: Terminal;
  android: Android;
  ios: Ios;
  desktop: Desktop;
  database: Database;
}

export interface PluginOptions {
  terminalOptions: TerminalOptions;
  androidOptions: AndroidOptions;
  iosOptions: IosOptions;
  desktopOptions: DesktopOptions;
  databaseOptions: DatabaseOptions;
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
  <T extends Rows>(actual: Known<T>, messageOrOptions?: Told): RowsChecks;
};

export type Expect<More = {}> = ExpectPlugins & { soft: ExpectPlugins } & PlaywrightExpect<More>;

export const expect: Expect;

export type Config<T = {}, W = {}> = PlaywrightTestConfig<Partial<PluginOptions> & T, W> & {
  /** Programs that are plugins by these names, from the folder of the config: `{ notes: './tools/notes.mjs' }`. */
  plugins?: Record<string, string>;
  /** Plugins for test files in other formats. */
  formats?: (string | { plugin: string; [option: string]: unknown })[];
  /** The plugin that knows the value of `{ secret: 'NAME' }` in the options of others. The environment does if there is none. */
  secrets?: string | { plugin: string; [option: string]: unknown };
};

export function defineConfig<T = {}, W = {}>(config: Config<T, W>, ...configs: Config<T, W>[]): Config<T, W>;
