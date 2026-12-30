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
