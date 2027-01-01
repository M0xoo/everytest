// The recorder and the judge against a small database of our own.
import assert from 'node:assert/strict';
import { mkdtempSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { test } from 'node:test';
import { Journal } from './journal.mjs';
import { counted, differences, pattern } from './judge.mjs';

const path = join(mkdtempSync(join(tmpdir(), 'effects-')), 'own.db');
const app = new DatabaseSync(path);
app.exec(`PRAGMA foreign_keys = ON; CREATE TABLE Role (id TEXT PRIMARY KEY); INSERT INTO Role VALUES ('admin');
  CREATE TABLE User (id TEXT PRIMARY KEY, name TEXT, createdAt INTEGER, photo BLOB);
  CREATE TABLE Note (id TEXT PRIMARY KEY, title TEXT, ownerId TEXT REFERENCES User(id) ON DELETE CASCADE)`);
const journal = new Journal(path);
function play({ title = 'hello', owner, isDeleted = true, isTwice = false, mail = 'Hi kody' } = {}) {
  const from = journal.last();
  const began = Date.now();
  const [user, note, other] = [randomUUID(), randomUUID(), randomUUID()];
  for (const id of [user, other]) app.prepare('INSERT INTO User VALUES (?, ?, ?, ?)').run(id, 'kody', Date.now(), Buffer.from('ab'));
  app.prepare('INSERT INTO Note VALUES (?, ?, ?)').run(note, 'draft', owner ? other : user);
  for (let time = 0; time < (isTwice ? 2 : 1); time++) app.prepare('UPDATE Note SET title = ? WHERE id = ?').run(title + (time ? '!' : ''), note);
  if (isDeleted) app.prepare('DELETE FROM User WHERE id = ?').run(user);
  const record = { began, changes: journal.since(from), rows: journal.rows(), mails: [{ to: 'kody', text: `${mail}, your code is ${String(Math.random()).slice(2, 8)} http://localhost/verify/${user}` }] };
  journal.clean();
  return record;
}
const wanted = pattern([play(), play(), play()]);

test('the same again is the same', () => assert.deepEqual(differences(wanted, play()), []));
test('compares to the letter and by identity', () => assert.ok(counted(wanted).same > 20 && counted(wanted).madeUp > 8));
test('a deletion that cascades is seen', () => assert.ok(play().changes.some((change) => change['DELETE Note'])));
test('tables of the project stay', () => assert.equal(journal.count('Role'), 1));
for (const [what, change] of Object.entries({ 'another text': { title: 'hell' }, 'another owner': { owner: 1 }, 'nothing deleted': { isDeleted: false }, 'done twice': { isTwice: true }, 'another mail': { mail: 'Hi kod' } })) {
  test(`finds ${what}`, () => assert.notDeepEqual(differences(wanted, play(change)), []));
}
