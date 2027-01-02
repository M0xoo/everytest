// Runs in Node, as it needs a part of Node that EveryTest does not have itself.
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

export type Entry = { name: string; list: number[]; note?: string; inner?: { deep: number }; self?: Entry };

export class Shelf {
  entries = new Map<string, Entry>();
  kept: any;
  paths: string[] = [];
  server = createServer((request, response) => {
    this.paths.push(request.url!);
    response.end('<title>Seen</title>');
  });

  add(name: string) {
    const entry: Entry = { name, list: [] };
    this.entries.set(name, entry);
    return entry;
  }
  get(name: string) {
    return this.entries.get(name)!;
  }
  push(name: string, ...numbers: number[]) {
    this.get(name).list.push(...numbers);
  }
  turnAround(name: string) {
    this.get(name).list.reverse();
  }
  replace(name: string, list: number[]) {
    this.get(name).list = list;
  }
  written(name: string) {
    return JSON.stringify(this.get(name));
  }
  tie(name: string) {
    const entry = this.get(name);
    entry.self = entry;
  }
  keep(value: any) {
    this.kept = value;
  }
  isKept(value: any) {
    return this.kept === value;
  }
  fill(options: { found: string[]; count?: number; old?: boolean }) {
    options.found.push('one', 'two');
    options.count = 2;
    delete options.old;
  }
  soon(list: string[], text: string) {
    setTimeout(() => list.push(text), 20);
  }
  tell(listener: (entry: Entry) => void, name: string) {
    listener(this.get(name));
    return this.get(name).list.length;
  }
  async tellLater(listener: (entry: Entry) => Promise<void>, name: string) {
    await listener(this.get(name));
    return this.get(name).list.length;
  }
  async listen() {
    await new Promise<void>((resolve) => this.server.listen(0, '127.0.0.1', resolve));
    return `http://127.0.0.1:${(this.server.address() as AddressInfo).port}`;
  }
  close() {
    this.server.close();
    this.server.closeAllConnections();
  }
}

export const counts = { calls: 0, names: [] as string[] };
export const count = (name: string) => {
  counts.calls += 1;
  counts.names.push(name);
  return counts;
};
