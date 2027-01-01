// A plugin that keeps entries, and what it is asked.
import { Plugin } from './plugin';

interface Entry { key: string; value: any; version: number }
interface Change { key: string; version?: number | null; value?: any; expires?: number }

export class Store extends Plugin {
  read = (key: string): Promise<Entry | null> => this.call('read', { key });
  list = (group: string, limit = 1000, after?: string): Promise<Entry[]> => this.call('list', { group, limit, after });
  write = (...changes: Change[]): Promise<boolean> => this.call('write', { changes: changes.map(change => ({ version: null, value: null, ...change })) });
}
