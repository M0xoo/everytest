import { expect, test } from '@playwright/test';

class Mug {
  size = 'small';
  seen = '';
  constructor(public name: string) {
    this.seen = name;
  }
}

class Cup extends Mug {
  handles = 1;
  constructor(public name: string, readonly size = 'big') {
    super(`a ${name}`);
    this.seen += ` is ${this.size}`;
  }
}

test('what a constructor is given becomes a field after super()', () => {
  const { name, size, seen, handles } = new Cup('cup');
  expect([name, size, seen, handles]).toEqual(['cup', 'big', 'a cup is big', 1]);
});

test('before the rest of the constructor', () => {
  class Crate {
    area: number;
    constructor(private readonly width: number) {
      this.area = this.width ** 2;
    }
  }
  expect(new Crate(3).area).toBe(9);
});
