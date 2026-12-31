// How a page looks: that it fits, that it can be read, and a picture of it for people.
import { join } from 'node:path';
import { expect } from '../server/team';

export const SIZES = [[1440, 900], [768, 1024], [390, 844]] as const;
export const SCHEMES = ['light', 'dark'] as const;

/** Text whose colour is too close to what is behind it, as WCAG measures it. */
function faint() {
  const canvas = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!;
  const channels = (color: string) => {
    canvas.clearRect(0, 0, 1, 1);
    canvas.fillStyle = color;
    canvas.fillRect(0, 0, 1, 1);
    return [...canvas.getImageData(0, 0, 1, 1).data];
  };
  const light = (color: number[]) => {
    const [r, g, b] = color.map(part => part / 255).map(part => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const found: string[] = [];
  for (const element of document.querySelectorAll('body *')) {
    const text = [...element.childNodes].filter(node => node.nodeType === 3).map(node => node.textContent!.trim()).join('');
    if (!text || !(element as HTMLElement).checkVisibility({ opacityProperty: true }) || element.closest('.skip, noscript')) continue;
    let behind: Element | null = element;
    while (behind && channels(getComputedStyle(behind).backgroundColor)[3] < 255) behind = behind.parentElement;
    const [a, b] = [light(channels(getComputedStyle(element).color)), light(channels(getComputedStyle(behind ?? document.documentElement).backgroundColor))];
    const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    if (contrast < 4.5) found.push(`${text.slice(0, 40)}: ${contrast.toFixed(2)}`);
  }
  return found;
}

/** Times on a line of time that run into each other. */
function crowded() {
  return [...document.querySelectorAll('.ticks')].flatMap(line => {
    const marks = [...line.children].filter(mark => (mark as HTMLElement).checkVisibility());
    return marks.slice(1).filter((mark, at) => mark.getBoundingClientRect().left < marks[at].getBoundingClientRect().right).map(mark => mark.textContent);
  });
}

/** Text that runs out of what it stands in. What scrolls or is cut on purpose may be longer. */
function spilled() {
  const found: string[] = [];
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const text = texts.currentNode;
    if (!text.textContent!.trim() || !text.parentElement!.checkVisibility({ visibilityProperty: true })) continue;
    const range = document.createRange();
    range.selectNodeContents(text);
    const right = Math.max(...[...range.getClientRects()].map(line => line.right));
    for (let around: Element | null = text.parentElement; around; around = around.parentElement) {
      const { display, overflowX, position } = getComputedStyle(around);
      if (display === 'inline' || display === 'contents') continue;
      if (overflowX !== 'visible') break;
      // The yellow of a marked word reaches a little further than its line.
      if (right > around.getBoundingClientRect().right + 3) {
        found.push(`${text.textContent!.trim().slice(0, 40)} in ${around.tagName.toLowerCase()}.${around.className}`);
        break;
      }
      // A menu that lies over the page may be wider than what opens it.
      if (position === 'absolute') break;
    }
  }
  return found;
}

/** Text with only a letter or two in a line, for want of room. */
function squeezed() {
  const found: string[] = [];
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const text = texts.currentNode;
    if (text.textContent!.trim().length < 6 || !text.parentElement!.checkVisibility({ visibilityProperty: true })) continue;
    const range = document.createRange();
    range.selectNodeContents(text);
    const { width, height } = range.getBoundingClientRect();
    if (width < 30 && height > 60) found.push(text.textContent!.trim().slice(0, 40));
  }
  return found;
}

/** Parts that scroll sideways though they should not. */
const sideways = () => [...document.querySelectorAll('.panel, .flat, .body, .middle, .times, .beside, .tests, .screen, .alone')].filter(part => part.scrollWidth > part.clientWidth + 1).map(part => part.className);

/** Checks the page that is open, and keeps a picture of it. */
export async function looksGood(page: any, name: string) {
  const { width } = page.viewportSize();
  const scheme = await page.evaluate(() => (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'));
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: join(__dirname, `.everytest/pictures/${name}-${width}-${scheme}.png`), fullPage: true });
  expect(await page.evaluate(() => document.documentElement.scrollWidth), `${name} is not wider than the screen`).toBeLessThanOrEqual(width);
  expect(await page.evaluate(spilled), `the text of ${name} stays in its place`).toEqual([]);
  expect(await page.evaluate(squeezed), `the text of ${name} has room`).toEqual([]);
  expect(await page.evaluate(sideways), `${name} does not scroll sideways`).toEqual([]);
  expect(await page.evaluate(crowded), `the times of ${name} are apart`).toEqual([]);
  expect(await page.evaluate(faint), `${name} can be read`).toEqual([]);
}
