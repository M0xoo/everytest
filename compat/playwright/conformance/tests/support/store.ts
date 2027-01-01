// Has nothing to do with Playwright, and uses what only Node has.
import { createHash } from 'node:crypto';
import { EventEmitter } from 'node:events';
import { setTimeout as sleep } from 'node:timers/promises';

export interface User {
  name: string;
  joined: Date;
}

export const settings = { visits: 0, tags: ['a'] };
export const LIMITS = [1, 2, 3] as const;

export class Account {
  #balance = 0;
  constructor(public owner: string) {}
  deposit(amount: number) {
    this.#balance += amount;
    return this;
  }
  get balance() {
    return this.#balance;
  }
  toString() {
    return `${this.owner}: ${this.#balance}`;
  }
}

export const digest = (text: string) => createHash('sha256').update(text).digest('hex').slice(0, 8);

export async function createUser(name: string): Promise<User> {
  await sleep(5);
  settings.visits++;
  return { name, joined: new Date(0) };
}

export async function fails(): Promise<never> {
  throw new RangeError('out of users');
}

const rows: string[] = [];
/** What database clients hand out: methods and data that a proxy answers for. */
export const client = {
  users: new Proxy({ add: (name: string) => rows.push(name), size: 0 }, {
    get: (target, name) => (name === 'size' ? rows.length : Reflect.get(target, name)),
  }),
};

const letters = new EventEmitter();
export const sendLetter = (text: string) => void letters.emit('letter', text);
export const nextLetter = () => new Promise<string>((resolve) => letters.once('letter', resolve));

export async function each(names: string[], visit: (name: string) => Promise<number>) {
  let total = 0;
  for (const name of names) total += await visit(name);
  return total;
}

export const fromEnvironment = () => process.env.FROM_TEST;
export const remember = (value: string) => void (process.env.FROM_HELPER = value);
