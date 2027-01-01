// Runs in Node, which cannot read decorators.
import { randomUUID } from 'node:crypto';

type Method = (this: any, ...given: any[]) => any;

export const loud = (target: Method, context: ClassMethodDecoratorContext): Method =>
  function (...given) {
    return `${String(context.name)}: ${target.call(this, ...given)}!`;
  };

const once = (target: (this: any) => any, { name }: ClassGetterDecoratorContext) =>
  function (this: any) {
    return (this[`${String(name)} once`] ??= target.call(this));
  };

const bound = (_: Method, context: ClassMethodDecoratorContext) => {
  context.addInitializer(function (this: any) {
    this[context.name] = this[context.name].bind(this);
  });
};

const twice = (_: undefined, __: ClassFieldDecoratorContext) => (value: number) => value * 2;
const named = (target: any, context: ClassDecoratorContext) => Object.assign(target, { label: `<${context.name}>` });

@named
export class Station {
  @twice level = 4;
  @twice static total = 5;

  @once
  private get id(): string {
    return randomUUID();
  }

  same = () => this.id === this.id;

  @bound
  read(): number {
    return this.level;
  }

  @loud
  @loud
  static hello(name: string) {
    return `hi ${name}`;
  }
}
