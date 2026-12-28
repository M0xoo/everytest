import type { Page } from '@playwright/test';

export type Point = { x: number; y: number };

/** Hands a function of the test on to the page. */
export const ask = <A, R>(page: Page, question: (given: A) => R | Promise<R>, given?: A) => page.evaluate(question as never, given) as Promise<R>;

export function bodyWidth(): number {
  type Size = { width: number };
  const size = document.body.getBoundingClientRect() as Size;
  return size.width;
}

export const describe = (texts: TemplateStringsArray, ...values: unknown[]) => texts.map((text, at) => text + (at in values ? `<${values[at]}>` : '')).join('');
