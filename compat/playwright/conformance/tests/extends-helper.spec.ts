import { expect, test } from '@playwright/test';
import { isBook, LogBook, titleOf } from './support/log-book';
import { Ship } from './support/ship';

class Diary extends LogBook {
  #secret = 'none';
  days: string[] = [];
  again = (line: string) => this.write(line);
  constructor(owner: string, public mark = '*') {
    super(owner);
    this.days.push('first');
  }
  title() {
    return `${super.title()}'s diary`;
  }
  write(line: string) {
    return `${this.mark ?? '-'} ${super.write(line)}`;
  }
  get secret() {
    return this.#secret;
  }
  set secret(secret: string) {
    this.#secret = secret.toUpperCase();
  }
  async day(name: string) {
    this.days.push(name);
    return this.later(name);
  }
}

class Travel extends Diary {
  title() {
    return `travels: ${super.title()}`;
  }
}

test('extends a class of a helper', async () => {
  const diary = new Diary('Ada');
  expect(diary.owner).toBe('Ada');
  expect(diary.lines).toBe(1);
  expect(diary.title()).toBe("Ada's diary");
  expect(diary.write('a')).toBe('* 2: a');
  expect(diary.again('b')).toBe('* 3: b');
  expect(await diary.day('c')).toBe("* 4: c by Ada's diary");
  expect(diary.days).toEqual(['first', 'c']);
  diary.lines = 10;
  expect(diary.write('d')).toBe('* 11: d');
});

test('the helper calls what the test wrote over', () => {
  expect(titleOf(new Diary('Ada'))).toBe("Ada's diary");
  expect(titleOf(new Travel('Ada'))).toBe("travels: Ada's diary");
  expect(titleOf(new LogBook('Ada'))).toBe('Ada');
});

test('knows whose it is', () => {
  const travel = new Travel('Ada');
  expect(travel instanceof Travel).toBe(true);
  expect(travel instanceof Diary).toBe(true);
  expect(travel instanceof LogBook).toBe(true);
  expect(new Diary('Ada') instanceof Travel).toBe(false);
  expect(travel).toBeInstanceOf(Diary);
  expect(isBook(travel)).toBe(true);
  expect(travel.constructor).toBe(Travel);
});

test('reads and sets members of both', () => {
  const diary = new Diary('Ada', '+');
  expect(diary.secret).toBe('none');
  diary.secret = 'x';
  expect(diary.secret).toBe('X');
  diary.mood = 'happy';
  expect(diary.title()).toBe("happy Ada's diary");
  expect(Diary.kind).toBe('paper');
  expect(LogBook.make('Bob').owner).toBe('Bob');
});

test('extends one that extends another', async () => {
  class Yacht extends Ship {
    sail(to: string) {
      return `fast ${super.sail(to)}`;
    }
  }
  expect(new Yacht('Bob').sail('Rome')).toBe('fast 2: to Rome');
});
