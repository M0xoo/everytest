type Answer = { stdout: string; stderr: string; exitCode: number };
type Within = { timeout?: number };

// Terminals

export type TerminalOptions = {
  columns?: number;
  rows?: number;
  /** The folder programs start in. */
  cwd?: string;
  /** Added to the environment; `null` removes a variable. */
  env?: Record<string, string | null>;
};

export type Style = {
  color?: string;
  background?: string;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  inverse?: boolean;
  strikethrough?: boolean;
};

/** A part of the screen, or all of it. */
export interface TerminalPart {
  /** Text on the screen, or a regular expression. */
  getByText(text: string | RegExp, options?: { exact?: boolean }): TerminalPart;
  /** One row of the screen, from 0, or from the end if negative. */
  row(index: number): TerminalPart;
  first(): TerminalPart;
  last(): TerminalPart;
  /** One of these, from 0. */
  nth(index: number): TerminalPart;
  /** Click in the middle of it. */
  click(options?: { button?: 'left' | 'middle' | 'right' }): Promise<void>;
  hover(): Promise<void>;
  /** The text on the screen, or of this part. */
  text(): Promise<string>;
  count(): Promise<number>;
  /** Whether it can be seen right now. */
  isVisible(): Promise<boolean>;
}

export interface Terminal extends TerminalPart {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: TerminalOptions): Promise<Terminal>;
  /** Start a command line, or a list of a program and its arguments. */
  run(command: string | string[], options?: TerminalOptions): Promise<void>;
  /** Run a command without a terminal. */
  exec(
    command: string | string[],
    options?: { cwd?: string; env?: Record<string, string | null>; input?: string },
  ): Promise<Answer>;
  type(text: string): Promise<void>;
  /** Type a text, if any, and press Enter. */
  submit(text?: string): Promise<void>;
  paste(text: string): Promise<void>;
  /** Press a key such as `Enter`, `Control+c` or `Shift+Tab`. */
  press(key: string): Promise<void>;
  /** Turn the mouse wheel by some lines, down if positive. */
  wheel(lines: number): Promise<void>;
  resize(size: { columns?: number; rows?: number }): Promise<void>;
  /** Send a signal, SIGTERM by default. */
  kill(signal?: string): Promise<void>;
  /** Wait for the program to end; answers its exit code. */
  waitForExit(options?: Within): Promise<number>;
  /** Everything printed so far, also what scrolled away. */
  output(): Promise<string>;
  /** The title the program gave its window. */
  title(): Promise<string>;
  cursor(): Promise<{ row: number; column: number; visible: boolean }>;
}

export interface TerminalChecks {
  not: TerminalChecks;
  toBeVisible(options?: Within): Promise<void>;
  toBeHidden(options?: Within): Promise<void>;
  /** It is there this many times. */
  toHaveCount(count: number, options?: Within): Promise<void>;
  toHaveText(text: string | RegExp, options?: Within): Promise<void>;
  /** Its text, or everything printed so far, has this in it. */
  toContainText(text: string | RegExp, options?: Within): Promise<void>;
  /** All of it looks like this. */
  toHaveStyle(style: Style, options?: Within): Promise<void>;
  toHaveTitle(title: string | RegExp, options?: Within): Promise<void>;
  /** The program ended with this code. */
  toHaveExitCode(code: number, options?: Within): Promise<void>;
}

// Phones

type Direction = 'up' | 'down' | 'left' | 'right';

/** Elements as Maestro selects them; texts are regular expressions of the whole text, in any case. */
export type Selector = {
  text?: string;
  id?: string;
  enabled?: boolean;
  selected?: boolean;
  checked?: boolean;
  focused?: boolean;
  width?: number;
  height?: number;
  tolerance?: number;
  /** Of `text`, `square` and `long-text`, with spaces between. */
  traits?: string;
  below?: Selector | string;
  above?: Selector | string;
  leftOf?: Selector | string;
  rightOf?: Selector | string;
  childOf?: Selector | string;
  containsChild?: Selector | string;
  containsDescendants?: (Selector | string)[];
  index?: number;
};

type Place = { x: number; y: number };

/** What is on the screen of a phone or in an app of the desktop: all of it, or what was selected. */
export interface App {
  /** By the words on it: a part of them in any case, a regular expression, or `{ exact: true }`. */
  getByText(text: string | RegExp, options?: { exact?: boolean }): App;
  getByRole(
    role: string,
    options?: { name?: string | RegExp; exact?: boolean; checked?: boolean; selected?: boolean; disabled?: boolean },
  ): App;
  /** By its label for accessibility. */
  getByLabel(text: string | RegExp, options?: { exact?: boolean }): App;
  /** By the hint of an empty field. */
  getByPlaceholder(text: string | RegExp, options?: { exact?: boolean }): App;
  getByTestId(id: string | RegExp): App;
  /** The first one that is like this, as in Maestro. */
  matching(selector: Selector | string): App;
  filter(options: { hasText?: string | RegExp; hasNotText?: string | RegExp }): App;
  first(): App;
  last(): App;
  /** The match at a position; negative ones count from the end. */
  nth(index: number): App;
  /** Tap it, once it can be. */
  tap(options?: Within & { position?: { x: number; y: number } }): Promise<void>;
  /** The same as `tap`. */
  click(options?: Within & { position?: { x: number; y: number } }): Promise<void>;
  doubleTap(options?: Within): Promise<void>;
  /** Hold a finger on it, for `duration` milliseconds. */
  longPress(options?: Within & { duration?: number }): Promise<void>;
  /** Move a finger over it, or over the screen; `distance` is from 0 to 1. */
  swipe(direction: Direction, options?: Within & { distance?: number }): Promise<void>;
  /** Move a finger from one place to another, as parts of the screen from 0 to 1. */
  drag(options: { from: Place; to: Place; duration?: number }): Promise<void>;
  /** Tap a place, as parts of the screen or of what was selected, or in pixels; `held` is in milliseconds. */
  tapAt(place: Place & { held?: number; pixels?: boolean }): Promise<void>;
  /** Wait until nothing has moved for `still` milliseconds, for `limit` at most. */
  waitUntilStill(options?: { still?: number; limit?: number }): Promise<void>;
  /** Scroll until it can be seen. */
  scrollIntoView(options?: Within & { direction?: Direction }): Promise<void>;
  /** Replace the text of a field. */
  fill(text: string, options?: Within): Promise<void>;
  clear(options?: Within): Promise<void>;
  /** Remove so many characters from the end of the field that has the focus, or all. */
  eraseText(count?: number): Promise<void>;
  hideKeyboard(): Promise<void>;
  /** Type a text into what has the focus, or into what was selected. */
  type(text: string, options?: Within): Promise<void>;
  /** Press a key such as `Enter` or `Back`. */
  press(key: string, options?: Within): Promise<void>;
  /** A PNG of the screen, in base64; `path` writes it there. */
  screenshot(options?: { path?: string }): Promise<string>;
  /** How many percent of the screen, or of what was selected, look like the PNG at `path`. */
  likeness(options: { path: string }): Promise<number>;
  textContent(options?: Within): Promise<string>;
  /** Where it is, as parts of the screen. */
  area(options?: Within): Promise<{ left: number; top: number; right: number; bottom: number }>;
  count(): Promise<number>;
  /** Whether it can be seen right now. */
  isVisible(): Promise<boolean>;
  /** What is on the screen, one element per line. */
  outline(): Promise<string>;
}

/** Like `{ camera: 'allow', location: 'deny' }`; `all` is for every permission. */
type Permissions = Record<string, string>;

interface Phone extends App {
  /** Start the app anew; `clear` empties it first, `url` opens that in it. */
  launch(options?: { clear?: boolean; url?: string }): Promise<void>;
  /** Start any app there is; `stop: false` leaves it running if it does. */
  launch(options: {
    package: string;
    clear?: boolean;
    permissions?: Permissions;
    arguments?: Record<string, string | number | boolean>;
    stop?: boolean;
  }): Promise<void>;
  /** Stop the app, or the one with this identifier. */
  stop(app?: string): Promise<void>;
  /** Delete what the app with this identifier stored. */
  clearData(app: string): Promise<void>;
  allow(app: string, permissions: Permissions): Promise<void>;
  setLocation(place: { latitude: number; longitude: number }): Promise<void>;
  /** Put pictures and videos into the gallery; takes the paths of the files. */
  addMedia(files: string[]): Promise<void>;
  /** Open an address, in whatever app is for it. */
  openUrl(url: string): Promise<void>;
  setOrientation(orientation: 'portrait' | 'landscape' | 'landscape-left' | 'landscape-right' | 'upside-down'): Promise<void>;
  setColorScheme(scheme: 'light' | 'dark'): Promise<void>;
  colorScheme(): Promise<string>;
  /** What was logged since the test began. */
  logs(): Promise<string>;
}

export interface Android extends Phone {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: AndroidOptions): Promise<Android>;
  /** Run a command on the device. */
  shell(command: string): Promise<Answer>;
  /** Take the device off the network, or back on it. */
  setOffline(offline: boolean): Promise<void>;
  isOffline(): Promise<boolean>;
  /** The activity in front. */
  activity(): Promise<string>;
}

export interface Ios extends Phone {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: IosOptions): Promise<Ios>;
  clearKeychain(): Promise<void>;
  /** Deliver a push notification to the app. */
  notify(payload: Record<string, unknown>): Promise<void>;
}

type PhoneOptions = {
  /** The app to install. */
  app?: string;
  /** How many devices may run, for as many tests at once. */
  devices?: number;
  /** Whether the app keeps what it stored in the test before. */
  keepData?: boolean;
  /** Whether the app is asked for its permissions instead of having them. */
  askPermissions?: boolean;
  /** Whether the test starts the app itself. */
  waits?: boolean;
};

export type AndroidOptions = PhoneOptions & {
  /** A device by its name in `adb devices`. Without it, any emulator, but never a real phone. */
  serial?: string;
  avd?: string;
  /** An app that is there already. */
  package?: string;
  /** The screen to start with. */
  activity?: string;
  /** Whether the app stays as it is when the test ends. */
  leavesRunning?: boolean;
  /** Ports of this computer that are `localhost` on the device too. */
  ports?: number[];
};

export type IosOptions = PhoneOptions & {
  /** A simulator of yours. Without it, tests have simulators of their own. */
  udid?: string;
  /** Like `iPhone 18 Pro`. */
  device?: string;
  /** An app that is there already. */
  bundleId?: string;
};

/** What was selected in an app of the desktop. */
export type DesktopPart = {
  [K in keyof App]: App[K] extends (...args: infer A) => App ? (...args: A) => DesktopPart : App[K];
} & {
  /** Open its context menu, as the right button does. */
  openMenu(options?: Within): Promise<void>;
};

export type Desktop = DesktopPart & {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: DesktopOptions): Promise<Desktop>;
  /** End the app and start it again. */
  launch(): Promise<void>;
  stop(): Promise<void>;
  /** Choose something in the menu bar, such as `menu('File', 'New')`. */
  menu(...path: string[]): Promise<void>;
  /** What the app wrote to its output since it began. */
  logs(): Promise<string>;
  /** The text on the clipboard that this app has for itself. */
  clipboard(): Promise<string>;
  setClipboard(text: string): Promise<void>;
};

export type DesktopOptions = {
  /** A program, or on a Mac a directory that ends in `.app`. */
  app?: string;
  args?: string[];
  env?: Record<string, string>;
  /** On a Mac, have its windows on the screen, behind the one in front: double clicks and dragging need it. */
  shown?: boolean;
};

export interface AppChecks {
  not: AppChecks;
  toBeVisible(options?: Within): Promise<void>;
  toBeHidden(options?: Within): Promise<void>;
  toHaveCount(count: number, options?: Within): Promise<void>;
  toHaveText(text: string | RegExp, options?: Within): Promise<void>;
  toContainText(text: string | RegExp, options?: Within): Promise<void>;
  /** The field holds this. */
  toHaveValue(value: string | RegExp, options?: Within): Promise<void>;
  toBeEnabled(options?: Within): Promise<void>;
  toBeDisabled(options?: Within): Promise<void>;
  /** It is checked or switched on. */
  toBeChecked(options?: Within): Promise<void>;
  toBeSelected(options?: Within): Promise<void>;
  toBeFocused(options?: Within): Promise<void>;
}

// Databases

export type Value = string | number | null;
export type Row = Record<string, Value>;

/** The rows of a table or of a statement, looked up anew each time. */
export interface Rows {
  rows(): Promise<Row[]>;
  /** The only row. */
  row(): Promise<Row>;
  /** The only value. */
  value(): Promise<Value>;
  count(): Promise<number>;
}

export interface Database {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: DatabaseOptions): Promise<Database>;
  /** Run one statement, with a value for each `?` or `$1` in it; answers how many rows it changed. */
  run(sql: string, ...values: unknown[]): Promise<number>;
  /** Run all statements of a file. */
  runFile(path: string): Promise<void>;
  /** Add a row, or a list of them, to a table. */
  insert(table: string, rows: Record<string, unknown> | Record<string, unknown>[]): Promise<void>;
  /** The rows that a statement answers, with a value for each `?` or `$1` in it. */
  query(sql: string, ...values: unknown[]): Rows;
  /** The rows of a table, or those with `{ column: value }`. */
  table(name: string, where?: Record<string, unknown>): Rows;
  /** Where the database is, for the app to connect to. */
  address(): Promise<string>;
}

export type DatabaseOptions = {
  /** The SQLite file it is in. Without a file, a url or a server, every test has an SQLite database of its own in memory. */
  file?: string;
  /** The address of the one database that all tests use. */
  url?: string;
  /**
   * Where every test gets a database of its own: the address of a server, an image to start one from, or `postgres`, `mysql` or
   * `mariadb` for the one that is installed.
   */
  server?: string;
  /** Files with statements that run when the test begins. */
  setup?: string[];
  /** Whether all that is in the file or at the url from before is deleted first. */
  fresh?: boolean;
};

export interface RowsChecks {
  not: RowsChecks;
  toHaveCount(count: number, options?: Within): Promise<void>;
  toBeEmpty(options?: Within): Promise<void>;
  /** These rows, in this order; columns that are left out do not matter. */
  toHaveRows(rows: Record<string, unknown>[], options?: Within): Promise<void>;
  /** One of the rows is like this; columns that are left out do not matter. */
  toContainRow(row: Record<string, unknown>, options?: Within): Promise<void>;
  /** The only value is this, or fits a regular expression. */
  toHaveValue(value: Value | boolean | RegExp, options?: Within): Promise<void>;
}

// Servers an app talks to

type Kept = {
  /** The address of the one that all tests use. */
  url?: string;
  /** Whether all that is at the url from before is deleted first. */
  fresh?: boolean;
};

/** What is at a key of Redis, or the names of keys. */
export interface RedisValue {
  /** A text, a list, or an object with the fields of a hash or the scores of a sorted set; `null` if there is nothing. */
  value(): Promise<any>;
}

export interface Redis {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: RedisOptions): Promise<Redis>;
  /** Run a command with its arguments; answers what the server says. */
  run(command: string, ...values: unknown[]): Promise<any>;
  /** Put a value at a key: a text or number, a list, or an object, which becomes a hash. */
  set(key: string, value: unknown): Promise<void>;
  /** What is at a key. */
  key(name: string): RedisValue;
  /** The names of the keys that fit a pattern such as `cart:*`, sorted. */
  keys(pattern: string): RedisValue;
  /** Where the server is, for the app to connect to. */
  address(): Promise<string>;
}

export type RedisOptions = Kept & {
  /**
   * Where every test gets a numbered database of its own: the address of a server, an image to start one from, or `redis` or
   * `valkey` for the one that is installed.
   */
  server?: string;
};

export interface RedisChecks {
  not: RedisChecks;
  toExist(options?: Within): Promise<void>;
  /** The value is this, or fits a regular expression. */
  toHaveValue(value: unknown, options?: Within): Promise<void>;
  /** The value has this item, or these fields. */
  toContain(part: unknown, options?: Within): Promise<void>;
  /** The value has so many items or fields, or so many keys fit. */
  toHaveCount(count: number, options?: Within): Promise<void>;
}

/** Messages that were sent, looked up anew each time. */
export interface Messages {
  /** What was sent, in this order: an object if it was JSON. */
  messages(): Promise<any[]>;
  count(): Promise<number>;
}

export interface MessagesChecks {
  not: MessagesChecks;
  toHaveCount(count: number, options?: Within): Promise<void>;
  toBeEmpty(options?: Within): Promise<void>;
  /** These messages, in this order; each can have more fields. */
  toHaveMessages(messages: unknown[], options?: Within): Promise<void>;
  /** One of the messages is this, has these fields, or fits a regular expression. */
  toContainMessage(message: unknown, options?: Within): Promise<void>;
}

export interface Kafka {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: KafkaOptions): Promise<Kafka>;
  /** Make a topic, with one partition unless you say how many. */
  createTopic(name: string, partitions?: number): Promise<void>;
  /** Send a message to a topic, an object as JSON. */
  send(topic: string, message: unknown, options?: { key?: string; partition?: number }): Promise<void>;
  /** The messages of a topic, only those with one key if you name it. */
  topic(name: string, key?: string): Messages;
  /** Where the broker is, for the app to connect to. */
  address(): Promise<string>;
}

export type KafkaOptions = {
  /** An image to start brokers from, one for each test that runs at the same time. */
  server?: string;
  /** The address of a broker that runs already. One test at a time uses it. */
  url?: string;
};

export interface RabbitMQ {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: RabbitMQOptions): Promise<RabbitMQ>;
  /** Make a queue, as the app would. */
  declare(queue: string): Promise<void>;
  /** Send a message to a queue, or to an exchange; an object is sent as JSON. */
  publish(to: string | { exchange: string; key?: string }, message: unknown): Promise<void>;
  /** The messages that were sent to a queue, or to an exchange, there with one key only if you name it. */
  published(to: string, key?: string): Messages;
  /** The messages that somebody got from a queue. */
  delivered(queue: string): Messages;
  /** Where the virtual host is, for the app to connect to. */
  address(): Promise<string>;
  /** Where the management plugin of the server is, with the user and the password. */
  management(): Promise<string>;
}

export type RabbitMQOptions = {
  /** Where every test gets a virtual host of its own: the address of a server, or an image to start one from. */
  server?: string;
  /** Where the management plugin of that server is, if not at the usual port. */
  management?: string;
};

export type MailMessage = {
  from: string;
  to: string;
  subject: string;
  text: string;
  html?: string;
  links: string[];
  attachments: { name: string | null; size: number }[];
};

/** The mails to an address, looked up anew each time. */
export interface Mails extends Messages {
  messages(): Promise<MailMessage[]>;
  /** Wait for a mail with a link, and answer where it leads; with a text or a regular expression, one that has this. */
  link(having?: string | RegExp, options?: Within): Promise<string>;
}

export interface Mail {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: MailOptions): Promise<Mail>;
  /** The mails to an address, or all of them without one. */
  to(address?: string): Mails;
  /** Where the mail server is, for the app to send to. */
  address(): Promise<string>;
}

export type MailOptions = {
  /** Where to listen, for an app that was started before the test. All tests share it then. */
  port?: number;
};

/** The documents of a collection, looked up anew each time. */
export interface Documents {
  documents(): Promise<Record<string, any>[]>;
  /** The only document. */
  document(): Promise<Record<string, any>>;
  count(): Promise<number>;
}

export interface MongoDB {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: MongoDBOptions): Promise<MongoDB>;
  /** Add a document, or a list of them, to a collection. */
  insert(collection: string, documents: Record<string, unknown> | Record<string, unknown>[]): Promise<void>;
  /** Run a database command; answers what the server says. */
  run(command: Record<string, unknown>): Promise<any>;
  /** The documents of a collection, or those that fit a filter. */
  find(collection: string, filter?: Record<string, unknown>): Documents;
  /** Where the database is, for the app to connect to. */
  address(): Promise<string>;
}

export type MongoDBOptions = Kept & {
  /**
   * Where every test gets a database of its own: the address of a server, an image to start one from, or `mongodb` for the one
   * that is installed.
   */
  server?: string;
};

export interface DocumentsChecks {
  not: DocumentsChecks;
  toHaveCount(count: number, options?: Within): Promise<void>;
  toBeEmpty(options?: Within): Promise<void>;
  /** These documents, in this order; each can have more fields. */
  toHaveDocuments(documents: Record<string, unknown>[], options?: Within): Promise<void>;
  /** One of the documents has these fields. */
  toContainDocument(document: Record<string, unknown>, options?: Within): Promise<void>;
}

/** What is at a key of a bucket. */
export interface S3Object {
  /** A text, or what its JSON says. */
  value(): Promise<any>;
  about(): Promise<{ size: number; type: string } | null>;
}

export interface S3Objects {
  /** The keys, sorted. */
  keys(): Promise<string[]>;
}

export interface S3 {
  /** One more of these, with options of its own; it ends with the test. */
  newSession(options?: S3Options): Promise<S3>;
  /** Write a text to a key, or an object as JSON. */
  put(key: string, value: unknown, options?: { type?: string }): Promise<void>;
  /** Write a file of the project to a key. */
  putFile(key: string, path: string, options?: { type?: string }): Promise<void>;
  object(key: string): S3Object;
  /** All that is there, or whose key begins with a text. */
  objects(prefix?: string): S3Objects;
  /** Where the bucket is, with the key and the secret to sign in with. */
  address(): Promise<string>;
}

export type S3Options = Kept & {
  /** Where every test gets a bucket of its own: the address of a server, or an image to start one from. */
  server?: string;
};

export interface S3ObjectChecks {
  not: S3ObjectChecks;
  toExist(options?: Within): Promise<void>;
  /** This is in it, or it fits a regular expression. */
  toHaveValue(value: unknown, options?: Within): Promise<void>;
}

export interface S3ObjectsChecks {
  not: S3ObjectsChecks;
  toHaveCount(count: number, options?: Within): Promise<void>;
}
