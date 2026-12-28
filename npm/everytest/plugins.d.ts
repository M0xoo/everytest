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
  /** What there is to see. */
  view(): Promise<unknown>;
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

/** What is on the screen of a phone: all of it, or what was selected. */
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
  /** Scroll until it can be seen. */
  scrollIntoView(options?: Within & { direction?: Direction }): Promise<void>;
  /** Replace the text of a field. */
  fill(text: string, options?: Within): Promise<void>;
  clear(options?: Within): Promise<void>;
  /** Type a text into what has the focus, or into what was selected. */
  type(text: string, options?: Within): Promise<void>;
  /** Press a key such as `Enter` or `Back`. */
  press(key: string, options?: Within): Promise<void>;
  /** A PNG of the screen, in base64; `path` writes it there. */
  screenshot(options?: { path?: string }): Promise<string>;
  textContent(options?: Within): Promise<string>;
  count(): Promise<number>;
  /** Whether it can be seen right now. */
  isVisible(): Promise<boolean>;
  /** What there is to see. */
  view(): Promise<unknown>;
  /** What is on the screen, one element per line. */
  outline(): Promise<string>;
}

interface Phone extends App {
  /** Start the app anew; `clear` empties it first, `url` opens that in it. */
  launch(options?: { clear?: boolean; url?: string }): Promise<void>;
  stop(): Promise<void>;
  /** Open an address, in whatever app is for it. */
  openUrl(url: string): Promise<void>;
  setOrientation(orientation: 'portrait' | 'landscape'): Promise<void>;
  setColorScheme(scheme: 'light' | 'dark'): Promise<void>;
  /** What was logged since the test began. */
  logs(): Promise<string>;
}

export interface Android extends Phone {
  /** Run a command on the device. */
  shell(command: string): Promise<Answer>;
  /** Take the device off the network, or back on it. */
  setOffline(offline: boolean): Promise<void>;
  /** The activity in front. */
  activity(): Promise<string>;
}

export interface Ios extends Phone {
  setLocation(place: { latitude: number; longitude: number }): Promise<void>;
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
