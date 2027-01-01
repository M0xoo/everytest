// Looks at a page as it is drawn, and says what a person would call broken: each fault with its element, its text and its numbers.
import type { Page } from 'everytest';

/** Runs in the page. The names of its rules are those in looks/rules.spec.ts, which has a page for each. */
function look(isFirst: boolean): { said: string; key: string; cut?: string }[] {
  const found = new Map<string, { said: string; more: number; cut?: string }>();
  const px = (number: number) => `${Math.round(number)} px`;
  // By characters: half an emoji is no text.
  const short = (text: string) => ([...text].length > 50 ? `${[...text].slice(0, 47).join('')}…` : text);
  const plain = (text: string | null | undefined) => (text ?? '').replace(/\s+/g, ' ').trim();
  const kind = (element: Element) => element.localName + [...element.classList].map(name => `.${name}`).join('');
  const where = (element: Element) => [element.parentElement?.closest('[class], [id], main, section, li, table') ?? null, element].filter(Boolean).map(one => kind(one!)).join(' ');
  /** The same fault in every row of a list is one fault. */
  const fault = (rule: string, element: Element, text: string, numbers: string, cut?: string) => {
    const key = `${rule} ${where(element)}`;
    const known = found.get(key);
    if (known) known.more++;
    else found.set(key, { said: `${rule}: ${where(element)} “${short(plain(text))}” ${numbers}`, more: 0, cut });
  };

  const styles = new Map<Element, CSSStyleDeclaration>();
  const style = (element: Element) => styles.get(element) ?? styles.set(element, getComputedStyle(element)).get(element)!;
  const rects = new Map<Element, DOMRect>();
  const rect = (element: Element) => rects.get(element) ?? rects.set(element, element.getBoundingClientRect()).get(element)!;
  const up = function* (element: Element | null) {
    for (; element; element = element.parentElement) yield element;
  };
  /** What an element has from those around it. In a list of a thousand rows most have it from the same ones. */
  const inherited = <T>(own: (element: Element, around: () => T) => T, none: T) => {
    const known = new Map<Element, T>();
    const of = (element: Element | null): T => {
      if (!element) return none;
      if (!known.has(element)) known.set(element, own(element, () => of(element.parentElement)));
      return known.get(element)!;
    };
    return Object.assign(of, { forget: () => known.clear() });
  };
  const isRoot = (element: Element) => element === document.body || element === document.documentElement;
  const isClipped = (way: string) => way === 'hidden' || way === 'clip';
  const isScrolled = (way: string) => way === 'auto' || way === 'scroll';

  /** Kept for screen readers, or shown only when it has the focus. */
  const isSpoken = inherited<boolean>((one, around) => {
    const { width, height, bottom, right } = rect(one);
    const { position, clipPath, overflowX } = style(one);
    if (position === 'absolute' || position === 'fixed') {
      if ((width <= 1 || height <= 1) && overflowX !== 'visible') return true;
      if (/inset\((50|100)%|circle\(0/.test(clipPath)) return true;
      if (one.matches('a[href^="#"]') && (bottom <= 0 || right <= 0)) return true;
    }
    return around();
  }, false);
  const isSeen = (element: Element) => element.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true }) && !isSpoken(element);

  const color = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true })!;
  const channels = new Map<string, number[]>();
  const rgba = (value: string) => {
    if (!channels.has(value)) {
      color.clearRect(0, 0, 1, 1);
      color.fillStyle = value;
      color.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = color.getImageData(0, 0, 1, 1).data;
      channels.set(value, [r, g, b, a / 255]);
    }
    return channels.get(value)!;
  };
  const over = (top: number[], under: number[]) => [0, 1, 2].map(at => top[at] * top[3] + under[at] * (1 - top[3])).concat(1);
  const light = (one: number[]) => {
    const [r, g, b] = one.map(part => part / 255).map(part => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const contrast = (one: number[], other: number[]) => {
    const [a, b] = [light(one), light(other)];
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  };
  const { colorScheme } = style(document.documentElement);
  const isDark = colorScheme.includes('dark') && (!colorScheme.includes('light') || matchMedia('(prefers-color-scheme: dark)').matches);
  /** The colours that can lie behind an element: more than one with a gradient, none with a picture. */
  const behind = inherited<number[][]>((one, around) => {
    const { backgroundColor, backgroundImage } = style(one);
    if (/url\(/.test(backgroundImage)) return [];
    const own = rgba(backgroundColor);
    const under = own[3] === 1 ? [own] : own[3] > 0 ? around().map(below => over(own, below)) : around();
    const stops = (backgroundImage.match(/(?:rgba?|color|oklch|oklab|lab|lch|hsla?)\([^()]*\)/g) ?? []).map(rgba).filter(stop => stop[3] > 0.05);
    return stops.length ? stops.flatMap(top => under.map(below => over(top, below))) : under;
  }, [isDark ? [18, 18, 18, 1] : [255, 255, 255, 1]]);
  const opacity = inherited<number>((one, around) => Number(style(one).opacity) * around(), 1);
  const blockOf = inherited<Element | null>((one, around) => (style(one).display === 'inline' ? around() : one), null);
  const isInScroller = inherited<boolean>((one, around) => !isRoot(one) && isScrolled(style(one).overflowX) || around(), false);

  /** Something with an edge that people see: a card, a panel, a cell, a button. */
  const isBox = (element: Element) => {
    const { borderLeftWidth, borderRightWidth, borderLeftColor, boxShadow, backgroundColor } = style(element);
    if (isRoot(element) || style(element).display === 'inline') return false;
    if (parseFloat(borderLeftWidth) && parseFloat(borderRightWidth) && rgba(borderLeftColor)[3] > 0.05) return true;
    if (boxShadow !== 'none' || element.matches('td, th')) return true;
    if (rgba(backgroundColor)[3] < 0.02) return false;
    const [own, under] = [behind(element)[0], element.parentElement && behind(element.parentElement)[0]];
    return Boolean(own && under && own.some((part, at) => Math.abs(part - under[at]) > 2));
  };
  /** Over the page on purpose: a menu, a dialog, a hint, a bar that stays. */
  const layer = (element: Element) => {
    for (const one of up(element)) {
      if (isRoot(one)) return null;
      const { position, zIndex } = style(one);
      if (one.matches(':modal, :popover-open, dialog, [role=menu], [role=listbox], [role=tooltip], [role=dialog]') || position === 'fixed' || position === 'sticky') return one;
      if (position === 'absolute' && zIndex !== 'auto' && rgba(style(one).backgroundColor)[3] > 0.9) return one;
    }
    return null;
  };

  const wide = document.documentElement.clientWidth;
  const modal = document.querySelector('dialog:modal');
  const all = [...(modal ?? document.body).querySelectorAll('*')].filter(element => !element.closest('noscript, script, style, template, svg *') && isSeen(element));

  // Every line of text, with the part of it that is not cut off.
  type Box = { left: number; right: number; top: number; bottom: number };
  type Line = Box & { element: Element; text: string; size: number; drawn: Box };
  const lines: Line[] = [];
  const whole = new Set<string>();
  const cut: { element: HTMLElement; text: string; by: Element; past: number }[] = [];
  for (const element of all) {
    for (const node of element.childNodes) {
      if (node.nodeType !== 3 || !plain(node.textContent)) continue;
      const range = document.createRange();
      const { fontSize, hyphens } = style(element);
      const size = parseFloat(fontSize);
      if (!size) continue;
      // Word by word, as the space at the end of a line may hang over. Words beside each other are one box again.
      const boxes: Box[] = [];
      const words = [...node.textContent!.matchAll(/\S+/g)];
      range.setStart(node, words[0].index);
      range.setEnd(node, words.at(-1)!.index + words.at(-1)![0].length);
      const line = range.getClientRects();
      const isLine = line.length === 1;
      for (const { 0: word, index } of isLine ? [words[0]] : words) {
        if (!isLine) {
          range.setStart(node, index);
          range.setEnd(node, index + word.length);
        }
        const parts = [...(isLine ? line : range.getClientRects())].filter(({ width, height }) => width > 0.5 && height > 1);
        const isOne = /^[\p{P}\p{S}]?[\p{L}\p{N}]{2,20}[\p{P}\p{S}]?$/u.test(word) && !/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]/u.test(word);
        // A word that is wider than a phone has to break, and a line may end between a sign and its word.
        const block = blockOf(element)!;
        const isFull = rect(block).width > wide * 0.7 && parts.reduce((sum, part) => sum + part.width, 0) > rect(block).width - size;
        const isApart = /^[\p{P}\p{S}]/u.test(word) && parts.length === 2 && parts[0].width < size * 0.7;
        if (isOne && !isFull && !isApart && !element.closest('pre') && hyphens !== 'auto' && parts.length > 1 && parts.at(-1)!.top > parts[0].top + size / 2) {
          fault('word broken', element, word, `goes on in the next line, in a place that is ${px(rect(element).width)} wide`);
        }
        for (const { left, right, top, bottom } of parts) {
          const last = boxes.at(-1);
          if (last && Math.abs(last.top - top) < 1 && left >= last.left && left - last.right < size * 2) last.right = Math.max(last.right, right);
          else boxes.push({ left, right, top, bottom });
        }
      }
      let past = 0;
      let blocker: Element | null = null;
      for (const box of boxes) {
        let { left, right, top, bottom } = box;
        for (const one of up(element)) {
          const { overflowX, overflowY, position } = style(one);
          const at = isRoot(one) ? { left: 0, right: wide, top: -Infinity, bottom: Infinity } : rect(one);
          // Clipping on the page itself hides what is beyond the window.
          if (overflowX !== 'visible' && one !== document.documentElement) {
            if (isClipped(overflowX) && !blocker?.contains(one)) {
              const gone = Math.max(at.left - left, right - at.right);
              if (gone > 2 && gone > past) [past, blocker] = [gone, one];
            }
            left = Math.max(left, at.left);
            right = Math.min(right, at.right);
          }
          if (overflowY !== 'visible' && !isRoot(one)) {
            const gone = Math.max(at.top - top, bottom - at.bottom);
            if (isClipped(overflowY) && gone > size * 0.45 && gone > past) [past, blocker] = [gone, one];
            top = Math.max(top, at.top);
            bottom = Math.min(bottom, at.bottom);
            // What scrolls can be brought into view, also when something around it cuts it off now.
            if (isScrolled(overflowY) || isScrolled(overflowX)) break;
          }
          if (position === 'fixed') break;
        }
        if (right - left > 1 && bottom - top > 1) lines.push({ element, text: plain(node.textContent), left, right, top, bottom, size, drawn: box });
      }
      if (blocker) cut.push({ element: element as HTMLElement, text: plain(node.textContent), by: blocker, past });
      else if (boxes.length) whole.add(plain(element.textContent));
    }
  }

  // Cut off: unless the whole is said elsewhere, or comes with the focus. Those that are left are pointed at by `audit`.
  let marks = 0;
  if (isFirst) for (const one of document.querySelectorAll('[data-audit]')) one.removeAttribute('data-audit');
  for (const { element, text, by, past } of cut) {
    const says = [...up(element)].flatMap(one => [one.getAttribute('title'), one.getAttribute('aria-label'), one.getAttribute('data-tip'), ...(one.getAttribute('aria-describedby') ?? '').split(' ').map(id => document.getElementById(id)?.textContent)]);
    // Half a number is another number.
    const isNumber = /^#?\d[\d.,]*$/.test(text);
    // What is squeezed to nothing cannot be pointed at.
    if (!isNumber && rect(by).width > parseFloat(style(element).fontSize) && (says.some(said => plain(said).includes(text)) || [...whole].some(said => said.includes(text)))) continue;
    // A picture of a program, not the program.
    if (element.closest('[aria-hidden=true], [inert]') && !element.closest('a, button')) continue;
    if (isFirst) element.dataset.audit ??= String(marks++);
    fault('cut off', element, text, `loses ${px(past)} at ${isRoot(by) ? 'the edge of the window' : kind(by)}, and nothing says the rest`, element.dataset.audit);
  }

  // What a field shows before anybody types, and the choice of a list, cannot be scrolled. What is wider than a phone fits in none.
  const pen = document.createElement('canvas').getContext('2d')!;
  for (const field of all.filter(one => one.matches('input:placeholder-shown, select:not([multiple], [size])')) as (HTMLInputElement | HTMLSelectElement)[]) {
    const isList = field instanceof HTMLSelectElement;
    const text = plain(isList ? field.selectedOptions[0]?.text : field.placeholder);
    const { font, fontSize, paddingLeft, paddingRight, appearance } = style(field);
    pen.font = font;
    const arrow = isList && appearance !== 'none' ? 16 : 0;
    const { width } = pen.measureText(text);
    const past = width - (field.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight) - arrow);
    if (past > parseFloat(fontSize) * 0.3 && width < wide * 0.7 && !field.title.includes(text)) fault('cut off', field, text, `loses ${px(past)} in its field, and nothing says the rest`);
  }

  // Sticks out: text of its own block, and of the card that holds it. Pictures and controls of the card.
  for (const { element, text, size, drawn: line } of lines) {
    let isBlock = true;
    // A line is higher than its letters, by how much is up to the font.
    pen.font = style(element).font;
    const letters = pen.measureText(text);
    for (const one of up(element)) {
      if (isRoot(one) || style(one).display === 'contents') break;
      const { overflowX, overflowY, position, display, transform } = style(one);
      if (overflowX !== 'visible' || overflowY !== 'visible') break;
      if (display === 'inline') continue;
      const at = rect(one);
      const holds = isBox(one);
      const past = Math.max(line.right - at.right, at.left - line.left);
      const below = Math.max(line.bottom - letters.fontBoundingBoxDescent - at.bottom, at.top - line.top - letters.fontBoundingBoxAscent + letters.actualBoundingBoxAscent);
      if ((isBlock || holds) && past > Math.max(2, size * 0.12)) {
        fault('sticks out', element, text, `goes ${px(past)} past the side of ${kind(one)}, which is ${px(at.width)} wide`);
        break;
      }
      if (holds && below > 1) {
        fault('sticks out', element, text, `goes ${px(below)} past the ${line.bottom > at.bottom ? 'bottom' : 'top'} of ${kind(one)}, which is ${px(at.height)} high`);
        break;
      }
      if (position === 'absolute' || position === 'fixed' || transform !== 'none') break;
      isBlock = false;
    }
  }
  const CONTROLS = 'a[href], button, input:not([type=hidden]), select, textarea, summary, [role=button], [role=link], [role=tab], [role=checkbox], [role=switch], [contenteditable=true]';
  for (const element of all.filter(one => one.matches(`${CONTROLS}, img, video, canvas, iframe, svg`))) {
    const own = rect(element);
    if (own.width < 2 || own.height < 2 || style(element).display === 'inline' && element.matches('a')) continue;
    let isMeant = false;
    for (const one of up(element)) {
      const { position, transform, marginLeft, marginRight, marginTop, marginBottom, overflowX, overflowY } = style(one);
      if (one !== element) {
        if (isRoot(one) || overflowX !== 'visible' || overflowY !== 'visible') break;
        const at = rect(one);
        const past = Math.max(own.right - at.right, at.left - own.left, own.bottom - at.bottom, at.top - own.top);
        if (past > 2 && isBox(one)) {
          fault('sticks out', element, plain(element.textContent) || element.getAttribute('aria-label') || element.getAttribute('alt') || '', `goes ${px(past)} past ${kind(one)}, which is ${px(at.width)} × ${px(at.height)}`);
          break;
        }
      }
      isMeant = position === 'absolute' || position === 'fixed' || transform !== 'none' || [marginLeft, marginRight, marginTop, marginBottom].some(margin => parseFloat(margin) < 0);
      if (isMeant) break;
    }
  }

  // On top of each other: two texts at one place, unless one is on something that lies over the page.
  const sorted = lines.map(line => ({ ...line, top: line.top + (line.bottom - line.top) * 0.22, bottom: line.bottom - (line.bottom - line.top) * 0.22 })).sort((a, b) => a.top - b.top);
  for (const [at, one] of sorted.entries()) {
    for (let next = at + 1; next < sorted.length && sorted[next].top < one.bottom; next++) {
      const other = sorted[next];
      const across = Math.min(one.right, other.right) - Math.max(one.left, other.left);
      const down = Math.min(one.bottom, other.bottom) - other.top;
      if (across < 3 || down < 2 || one.element === other.element && one.text === other.text) continue;
      if (layer(one.element) !== layer(other.element)) continue;
      // What is scrolled away in a list lies under nothing.
      const [x, y] = [Math.max(one.left, other.left) + across / 2, other.top + down / 2];
      const isAway = [[one, other], [other, one]].some(([line, rival]) => [...up(line.element)].some(pane => {
        const at = rect(pane);
        return !isRoot(pane) && isScrolled(style(pane).overflowY) && !pane.contains(rival.element) && (x < at.left || x > at.right || y < at.top || y > at.bottom);
      }));
      if (isAway) continue;
      fault('on top of each other', one.element, one.text, `and ${where(other.element)} “${short(other.text)}” share ${px(across)} × ${px(down)}`);
    }
  }

  // Sideways: the page, and what makes it so wide.
  const page = document.scrollingElement!;
  if (page.scrollWidth > wide + 1 && ![document.documentElement, document.body].some(one => isClipped(style(one).overflowX))) {
    const widest = all.filter(one => ![...up(one.parentElement)].some(over => !isRoot(over) && style(over).overflowX !== 'visible')).sort((a, b) => rect(b).right - rect(a).right)[0] ?? document.body;
    fault('scrolls sideways', widest, widest.textContent ?? '', `the page is ${px(page.scrollWidth)} in a window of ${px(wide)}`);
  }

  // Contrast, as WCAG measures it: 4.5, and 3 for large text and for marks such as ✓.
  for (const element of all) {
    const text = plain([...element.childNodes].filter(node => node.nodeType === 3).map(node => node.textContent).join(' '));
    const field = element.matches('input, textarea') ? (element as HTMLInputElement) : null;
    const hint = field && !field.value ? field.placeholder : '';
    if (!text && !hint && !field?.value || element.matches(':disabled, :disabled *, [aria-disabled=true], [aria-disabled=true] *, option') || !/[\p{L}\p{N}\p{S}]/u.test(text || hint || field!.value) || /^\p{Emoji_Presentation}+$/u.test(text)) continue;
    const { fontSize, fontWeight, webkitTextFillColor } = style(element);
    const top = rgba(hint ? getComputedStyle(element, '::placeholder').color : webkitTextFillColor);
    const worst = Math.min(...behind(element).map(under => contrast(over([...top.slice(0, 3), top[3] * opacity(element)], under), under)));
    const isLarge = parseFloat(fontSize) >= 24 || parseFloat(fontSize) >= 18.66 && Number(fontWeight) >= 700;
    const least = isLarge || !/[\p{L}\p{N}]/u.test(text || hint || field!.value) ? 3 : 4.5;
    if (worst < least - 0.01) fault('too little contrast', element, text || hint || field!.value, `has ${worst.toFixed(2)}, and needs ${least}`);
  }

  for (const picture of all.filter(one => one.localName === 'img') as HTMLImageElement[]) {
    if (picture.complete && !picture.naturalWidth && picture.src) fault('picture missing', picture, picture.alt, 'is drawn as a broken picture');
  }

  // Colour alone: small shapes of one kind in several colours, and no word that goes with each colour.
  const shapes = new Map<string, Map<string, Set<string>[]>>();
  const mute = new Map<string, Element>();
  for (const element of all) {
    const { width, height } = rect(element);
    const { backgroundColor, color, fill } = style(element);
    const isShape = width > 2 && height > 2 && width <= 24 && height <= 24 && !element.textContent!.trim() && !element.closest('a[aria-label], button, [title], [role=img]');
    if (!isShape || element.localName === 'img') continue;
    const paint = rgba(backgroundColor)[3] > 0.5 ? backgroundColor : element.localName === 'svg' ? `${color} ${fill} ${element.innerHTML}` : '';
    if (!paint) continue;
    const row = element.closest('li, tr, a, p') ?? element.parentElement!;
    const words = new Set(plain(row.textContent).toLowerCase().match(/[\p{L}]+/gu) ?? []);
    const of = `${element.localName} ${where(row)}`;
    const colors = shapes.get(of) ?? new Map<string, Set<string>[]>();
    shapes.set(of, colors.set(paint, [...(colors.get(paint) ?? []), words]));
    mute.set(of, element);
  }
  for (const [of, colors] of shapes) {
    const isSaid = [...colors].every(([one, rows]) => rows.length < 2 || [...rows[0]].some(word => rows.every(row => row.has(word)) && [...colors].every(([other, others]) => other === one || others.every(row => !row.has(word)))));
    if (colors.size > 1 && !isSaid) fault('colour alone', mute.get(of)!, mute.get(of)!.parentElement!.textContent ?? '', `${colors.size} colours, and no word that says what they mean`);
  }

  // Controls: inside the window, and nothing over them once they are scrolled to.
  const controls = all.filter(one => one.matches(CONTROLS) && !one.matches(':disabled, [inert] *') && rect(one).width > 1 && rect(one).height > 1);
  const name = (element: Element) => element.getAttribute('aria-label') || plain(element.textContent) || element.getAttribute('name') || (element as HTMLInputElement).placeholder || '';
  const before = [scrollX, scrollY];
  for (const element of controls) {
    const { left, right, width } = rect(element);
    const scrolls = isInScroller(element.parentElement);
    if (!scrolls && (left < -2 || right > wide + 2)) {
      fault('outside the window', element, name(element), `${px(width)} wide, from ${px(left)} to ${px(right)} in a window of ${px(wide)}`);
      continue;
    }
    if (style(element).pointerEvents === 'none') continue;
    let now = element.getClientRects()[0];
    if (!now) continue;
    if (now.top < innerHeight * 0.2 || now.bottom > innerHeight * 0.8 || scrolls) {
      element.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      now = element.getClientRects()[0];
    }
    // What stays while the page scrolls may come into view further down.
    for (let at = scrollY; now.top + now.height / 2 > innerHeight && at < page.scrollHeight; at += innerHeight / 4) {
      scrollTo(0, at);
      now = element.getClientRects()[0];
    }
    const x = now.left + now.width / 2;
    const y = now.top + now.height / 2;
    if (y < 0 || y > innerHeight || x < 0 || x > innerWidth) {
      fault('outside the window', element, name(element), `its middle is at ${px(x)}, ${px(y)} in a window of ${px(innerWidth)} × ${px(innerHeight)}, however far one scrolls`);
      continue;
    }
    const hit = document.elementFromPoint(x, y);
    const isOwn = !hit || element.contains(hit) || hit.contains(element) || (element as HTMLInputElement).labels && [...(element as HTMLInputElement).labels!].some(label => label.contains(hit));
    if (isOwn) continue;
    // A menu that is open can be closed again.
    const cover = layer(hit);
    if (cover && !['fixed', 'sticky'].includes(style(cover).position) && !cover.contains(element)) continue;
    fault('covered', element, name(element), `${where(hit)} “${short(plain(hit.textContent))}” lies over its middle`);
  }
  scrollTo(before[0], before[1]);

  // Focus: something about the control, or around it, has to change so that it is seen. One of a kind is enough.
  const LOOKS = ['outlineStyle', 'outlineWidth', 'outlineColor', 'boxShadow', 'borderTopColor', 'borderBottomColor', 'borderBottomWidth', 'backgroundColor', 'backgroundImage', 'color', 'textDecorationLine', 'opacity', 'transform', 'filter'] as const;
  const had = document.activeElement as HTMLElement | null;
  const kinds = new Set<string>();
  for (const element of controls as HTMLElement[]) {
    if (element.tabIndex < 0 || kinds.has(where(element))) continue;
    kinds.add(where(element));
    const parent = element.parentElement!;
    const around = [...new Set([element, parent, parent.parentElement ?? parent, ...element.children, ...[...parent.children].slice(0, 40)])];
    const state = () => around.map(one => {
      const now = getComputedStyle(one);
      const looks: string[] = LOOKS.map(key => now[key]);
      // An outline that is not drawn has a colour and a width all the same.
      if (now.outlineStyle === 'none' || !parseFloat(now.outlineWidth)) looks.splice(0, 3, '', '', '');
      return looks;
    });
    (document.activeElement as HTMLElement | null)?.blur();
    const without = state();
    element.focus({ preventScroll: true });
    if (document.activeElement !== element) continue;
    const focused = state();
    const changed = around.filter((_, at) => focused[at].join() !== without[at].join());
    if (!changed.length) {
      fault('focus is not seen', element, name(element), 'nothing changes when it has the focus');
      continue;
    }
    // An outline alone has to stand out, and not be cut off on every side.
    const [ring] = changed;
    const only = changed.length === 1 && focused[around.indexOf(ring)].slice(3).join() === without[around.indexOf(ring)].slice(3).join();
    if (!only) continue;
    const now = getComputedStyle(ring);
    ring.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    const own = ring.getBoundingClientRect();
    const stack = document.elementsFromPoint(own.left + own.width / 2, own.top + own.height / 2);
    // It can lie on something that it is not in.
    const below = stack.slice(stack.indexOf(ring) + 1).find(one => !ring.contains(one)) ?? ring.parentElement ?? ring;
    // The focus may have changed them.
    behind.forget();
    const best = now.outlineStyle === 'auto' ? 21 : Math.max(0, ...behind(below).map(under => contrast(over(rgba(now.outlineColor), under), under)));
    if (best < 3) fault('focus is not seen', element, name(element), `its outline has a contrast of ${best.toFixed(2)}, and needs 3`);
    const reach = parseFloat(now.outlineOffset) + 1;
    const box = { left: own.left - reach, right: own.right + reach, top: own.top - reach, bottom: own.bottom + reach };
    for (const one of up(ring.parentElement)) {
      if (isRoot(one) || style(one).overflowX === 'visible') continue;
      const at = one.getBoundingClientRect();
      if (box.left < at.left && box.right > at.right && box.top < at.top && box.bottom > at.bottom) {
        fault('focus is not seen', element, name(element), `its outline is cut off by ${kind(one)}`);
        break;
      }
    }
  }
  (document.activeElement as HTMLElement | null)?.blur();
  had?.focus?.({ preventScroll: true });

  return [...found].map(([key, { said, more, cut }]) => ({ key, said: more ? `${said} (and ${more} more like it)` : said, cut }));
}

/** The faults of the page that is open, none if it is as it should be. */
export async function audit(page: Page): Promise<string[]> {
  // Nothing is caught in the middle of a movement.
  await page.evaluate(async () => {
    const still = new CSSStyleSheet();
    still.replaceSync('*, *::before, *::after { transition: none !important; animation-duration: 0s !important; animation-delay: 0s !important; scroll-behavior: auto !important; caret-color: transparent !important; }');
    if (!document.adoptedStyleSheets.length) document.adoptedStyleSheets = [still];
    await document.fonts.ready;
  });
  // From here on the browser shows the focus as it does for people who use the keyboard.
  await page.keyboard.press('Shift');
  const faults = await page.evaluate(look, true);
  const kept: string[] = [];
  for (const { said, key, cut } of faults) {
    // The whole may come when it is pointed at.
    if (cut !== undefined) {
      await page.locator(`[data-audit="${cut}"]`).hover({ force: true });
      if (!(await page.evaluate(look, false)).some(now => now.key === key)) continue;
    }
    kept.push(said);
  }
  return kept;
}

/** Makes all text twice as large, as people do who see badly. The boxes stay. */
export async function doubled(page: Page) {
  await page.evaluate(() => {
    const sizes = [...document.querySelectorAll<HTMLElement>('body, body *')].map(element => {
      const { fontSize, lineHeight } = getComputedStyle(element);
      return { element, size: parseFloat(fontSize), line: parseFloat(lineHeight) };
    });
    for (const { element, size, line } of sizes) {
      element.style?.setProperty('font-size', `${size * 2}px`, 'important');
      if (line) element.style?.setProperty('line-height', `${line * 2}px`, 'important');
    }
  });
}
