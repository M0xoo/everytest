// Has nothing to do with Playwright, and uses what only Node has.
import { gzipSync } from 'node:zlib';

export class LogBook {
  static make(owner: string) {
    return new this(owner);
  }
  static kind = 'paper';
  lines = 0;
  constructor(public owner: string) {
    this.write(`of ${this.title()}`);
  }
  title() {
    return this.owner;
  }
  write(line: string) {
    this.lines += gzipSync(line).length > 0 ? 1 : 0;
    return `${this.lines}: ${line}`;
  }
  async later(line: string) {
    return this.write(`${line} by ${this.title()}`);
  }
  set mood(mood: string) {
    this.owner = `${mood} ${this.owner}`;
  }
}

export const titleOf = (book: LogBook) => book.title();
export const isBook = (thing: unknown) => thing instanceof LogBook;
