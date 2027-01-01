import { expect, test } from '@playwright/test';
import { ask, bodyWidth, describe, type Point } from './support/in-page';

test('gives the page functions that were handed on', async ({ page }) => {
  await page.goto('/form');
  expect(await ask(page, () => document.title)).toBe('Conformance');
  expect(await ask(page, ({ x, y }: Point): number => x + y + window.scrollX, { x: 1, y: 2 })).toBe(3);
  expect(await ask(page, bodyWidth)).toBeGreaterThan(100);
  const later = async () => {
    await new Promise((resolve) => requestAnimationFrame(resolve));
    return new Intl.NumberFormat('en-GB').format(1234.5);
  };
  expect(await page.evaluate(later)).toBe('1,234.5');
  const isThere = (name: string) => !!document.getElementById(name);
  await page.waitForFunction(isThere, 'who');
  expect(await page.locator('#who').evaluate(function (this: unknown, element) { return element.id; })).toBe('who');
  await page.addInitScript(bodyWidth);
});

test('misses names of a page when it runs a function itself', () => {
  expect(typeof window).toBe('undefined');
  expect(() => bodyWidth()).toThrow('document is not defined');
  expect(() => (undeclared as number)).toThrow('undeclared is not defined');
});

declare const undeclared: unknown;

test('calls functions with templates', () => {
  expect(describe`a${1}b${'c'}`).toBe('a<1>b<c>');
  expect(describe`\n`).toBe('\n');
  expect(String.raw`\n${2}`).toBe('\\n2');
});

test('a page function given to a helper speaks of the page', async ({ page }) => {
  const inPage = <T,>(what: () => T) => page.evaluate(what);
  expect(await inPage(() => navigator.userAgent)).toContain('Mozilla');
  expect(navigator.hardwareConcurrency).toBeGreaterThan(0);
});
