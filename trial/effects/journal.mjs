// What a test leaves in a SQLite database, seen from the database itself: triggers write down every change, whoever makes it.
import { DatabaseSync } from 'node:sqlite';

const quoted = (name) => `"${name}"`;

export class Journal {
  constructor(path) {
    this.db = new DatabaseSync(path);
    this.db.exec('PRAGMA busy_timeout = 10000');
    this.db.exec('CREATE TABLE IF NOT EXISTS zz_journal (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT, op TEXT, old TEXT, new TEXT)');
    const names = this.db.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all().map(({ name }) => name);
    this.tables = names.filter((name) => !/^(sqlite_|_prisma_migrations|zz_journal)/.test(name)).sort();
    this.columns = new Map(this.tables.map((name) => [name, this.db.prepare(`PRAGMA table_info(${quoted(name)})`).all().map((column) => column.name)]));
    for (const name of this.tables) {
      const row = (which) => `json_object(${this.columns.get(name).map((column) => `'${column}', CASE typeof(${which}.${quoted(column)}) WHEN 'blob' THEN 'hex:' || hex(${which}.${quoted(column)}) ELSE ${which}.${quoted(column)} END`).join(', ')})`;
      for (const [op, old, now] of [['INSERT', 'NULL', row('NEW')], ['UPDATE', row('OLD'), row('NEW')], ['DELETE', row('OLD'), 'NULL']]) {
        this.db.exec(`CREATE TRIGGER IF NOT EXISTS ${quoted(`zz_${name}_${op}`)} AFTER ${op} ON ${quoted(name)} BEGIN INSERT INTO zz_journal (name, op, old, new) VALUES ('${name}', '${op}', ${old}, ${now}); END`);
      }
    }
    // Tables that the project itself fills are left alone between the tests.
    this.own = this.tables.filter((name) => this.count(name) > 0);
  }

  count(name) {
    return this.db.prepare(`SELECT count(*) AS n FROM ${quoted(name)}`).get().n;
  }

  last() {
    return this.db.prepare('SELECT coalesce(max(id), 0) AS id FROM zz_journal').get().id;
  }

  /** Every change after `from`, in order. Of a changed row its key and the new values of what changed. */
  since(from) {
    return this.db.prepare('SELECT * FROM zz_journal WHERE id > ? ORDER BY id').all(from).map(({ name, op, old, new: now }) => {
      const [before, after] = [JSON.parse(old ?? 'null'), JSON.parse(now ?? 'null')];
      const row = op === 'UPDATE' ? Object.fromEntries(Object.entries(after).filter(([column, value]) => column === 'id' || value !== before[column])) : (after ?? before);
      return { [`${op} ${name}`]: row };
    });
  }

  /** What is in the tables that were empty before. */
  rows() {
    return Object.fromEntries(this.tables.filter((name) => !this.own.includes(name) && this.count(name)).map((name) => {
      const columns = this.columns.get(name).map((column) => `CASE typeof(${quoted(column)}) WHEN 'blob' THEN 'hex:' || hex(${quoted(column)}) ELSE ${quoted(column)} END AS ${quoted(column)}`);
      return [name, this.db.prepare(`SELECT ${columns.join(', ')} FROM ${quoted(name)} ORDER BY rowid`).all().map((row) => ({ ...row }))];
    }));
  }

  clean() {
    this.db.exec('PRAGMA foreign_keys = ON');
    for (const name of this.tables) if (!this.own.includes(name)) this.db.exec(`DELETE FROM ${quoted(name)}`);
  }
}
