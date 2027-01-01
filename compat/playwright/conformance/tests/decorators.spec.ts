import './support/marks';
import { test, expect, type Page } from '@playwright/test';
import { Station } from './support/marks';

const said: string[] = [];

/** As the documentation of Playwright has it. */
function step(target: Function, context: ClassMethodDecoratorContext) {
  return function replacementMethod(this: any, ...args: any) {
    const name = this.constructor.name + '.' + (context.name as string);
    return test.step(name, async () => {
      said.push(name);
      return await target.call(this, ...args);
    });
  };
}

const mark = (text: string) => (target: any, context: DecoratorContext) => {
  said.push(`${context.kind} ${String(context.name)} ${text}`);
  context.addInitializer(function (this: any) {
    said.push(`${text} begins`);
  });
};
const doubled = (_: undefined, __: ClassFieldDecoratorContext) => (value: number) => value * 2;

class Base {
  constructor(readonly page: Page) {}
  @step
  async open(path: string) {
    await this.page.goto(path);
    return this.page.url();
  }
}

@mark('one')
class FormPage extends Base {
  @doubled size = 2;

  @step
  async open(path: string) {
    return `opened ${await super.open(path)}`;
  }

  @mark('two')
  get title() {
    return this.page.title();
  }

  @mark('three')
  static make(page: Page) {
    return new FormPage(page);
  }
}

test('decorators of a page object', async ({ page }) => {
  expect(said.splice(0)).toEqual(['method make three', 'getter title two', 'class FormPage one', 'three begins', 'one begins']);
  const form = FormPage.make(page);
  expect(said.splice(0)).toEqual(['two begins']);
  expect(form.size).toBe(4);
  expect(await form.open('/form')).toMatch(/^opened http.*\/form$/);
  expect(said.splice(0)).toEqual(['FormPage.open', 'FormPage.open']);
  expect(typeof (await form.title)).toBe('string');
});

test('decorators of a library', () => {
  const station = new Station();
  expect(station.level).toBe(8);
  expect(Station.total).toBe(10);
  expect((Station as any).label).toBe('<Station>');
  expect(station.same()).toBe(true);
  expect(Station.hello('you')).toBe('hello: hello: hi you!!');
  const { read } = station;
  expect(read()).toBe(8);
});

test('functions called as something else', () => {
  function sum(this: { start: number }, ...more: number[]) {
    return more.reduce((a, b) => a + b, this.start);
  }
  expect(sum.call({ start: 1 }, 2, 3)).toBe(6);
  expect(sum.apply({ start: 1 }, [2, 3])).toBe(6);
  expect(sum.bind({ start: 1 }, 2)(4)).toBe(7);
  expect(sum.name).toBe('sum');
});
