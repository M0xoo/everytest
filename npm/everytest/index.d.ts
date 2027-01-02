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
  Documents,
  DocumentsChecks,
  Ios,
  IosOptions,
  Kafka,
  KafkaOptions,
  Mail,
  MailOptions,
  Messages,
  MessagesChecks,
  MongoDB,
  MongoDBOptions,
  RabbitMQ,
  RabbitMQOptions,
  Redis,
  RedisChecks,
  RedisOptions,
  RedisValue,
  Rows,
  RowsChecks,
  S3,
  S3Object,
  S3ObjectChecks,
  S3Objects,
  S3ObjectsChecks,
  S3Options,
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
  redis: Redis;
  mongodb: MongoDB;
  rabbitmq: RabbitMQ;
  kafka: Kafka;
  mail: Mail;
  s3: S3;
}

export interface PluginOptions {
  terminalOptions: TerminalOptions;
  androidOptions: AndroidOptions;
  iosOptions: IosOptions;
  desktopOptions: DesktopOptions;
  databaseOptions: DatabaseOptions;
  redisOptions: RedisOptions;
  mongodbOptions: MongoDBOptions;
  rabbitmqOptions: RabbitMQOptions;
  kafkaOptions: KafkaOptions;
  mailOptions: MailOptions;
  s3Options: S3Options;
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
  <T extends Documents>(actual: Known<T>, messageOrOptions?: Told): DocumentsChecks;
  <T extends Messages>(actual: Known<T>, messageOrOptions?: Told): MessagesChecks;
  <T extends S3Object>(actual: Known<T>, messageOrOptions?: Told): S3ObjectChecks;
  <T extends S3Objects>(actual: Known<T>, messageOrOptions?: Told): S3ObjectsChecks;
  <T extends RedisValue>(actual: Known<T>, messageOrOptions?: Told): RedisChecks;
};

export type Expect<More = {}> = ExpectPlugins & { soft: ExpectPlugins } & PlaywrightExpect<More>;

export const expect: Expect;

export type Config<T = {}, W = {}> = PlaywrightTestConfig<Partial<PluginOptions> & T, W> & {
  /** Programs that are plugins by these names, from the folder of the config: `{ notes: './tools/notes.mjs' }`. */
  plugins?: Record<string, string>;
  /** Plugins for test files in other formats. */
  formats?: (string | { plugin: string; [option: string]: unknown })[];
  /** Plugins with pages for EveryTest Studio. */
  studio?: (string | { plugin: string; [option: string]: unknown })[];
  /** The plugin that knows the value of `{ secret: 'NAME' }` in the options of others. The environment does if there is none. */
  secrets?: string | { plugin: string; [option: string]: unknown };
};

export function defineConfig<T = {}, W = {}>(config: Config<T, W>, ...configs: Config<T, W>[]): Config<T, W>;
