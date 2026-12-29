// Says what a step does and why it failed, the way people would. It reads the title of a step, which is the code of the test.

function endOf(text, from) {
  for (let at = from + 1; at < text.length; at++) {
    if (text[at] === '\\') at++;
    else if (text[at] === text[from]) return at;
  }
  return -1;
}

function closing(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    const letter = text[at];
    if ('\'"`'.includes(letter)) {
      at = endOf(text, at);
      if (at < 0) return -1;
    } else if ('([{'.includes(letter)) depth++;
    else if (')]}'.includes(letter) && --depth === 0) return at;
  }
  return -1;
}

/** The calls of a chain in order, or none if `text` is not one. */
export function chain(text) {
  const calls = [];
  let at = 0;
  while (at < text.length) {
    const start = at;
    while (/[\w$]/.test(text[at] ?? '')) at++;
    if (at === start) return [];
    const name = text.slice(start, at);
    let given = '';
    if (text[at] === '(') {
      const end = closing(text, at);
      if (end < 0) return [];
      given = text.slice(at + 1, end);
      at = end + 1;
    }
    calls.push({ name, given, start });
    while (/[\s.]/.test(text[at] ?? '')) at++;
  }
  return calls;
}

/** The first string or regular expression in `given`, without its quotes. */
function literal(given) {
  const from = given.search(/['"`/]/);
  const end = from < 0 ? -1 : endOf(given, from);
  if (end < 0) return undefined;
  const inside = given.slice(from + 1, end);
  return given[from] === '/' ? inside.replace(/^\^|\$$/g, '') : inside.replace(/\\(.)/g, (_, letter) => (letter === 'n' ? ' ' : letter));
}

const called = given => (given.includes('name:') ? literal(given.slice(given.indexOf('name:'))) : undefined);
const finds = name => name.startsWith('getBy') || name === 'locator' || name === 'frameLocator';
const quoted = text => `“${text}”`;
const upper = text => text.charAt(0).toUpperCase() + text.slice(1);
const spaced = name => name.replace(/[A-Z]/g, letter => ` ${letter.toLowerCase()}`).trim();

/** What a person would call the thing that these calls find. */
function thing(calls) {
  const at = calls.findLastIndex(call => finds(call.name));
  if (at < 0) return calls.length ? `the ${calls[0].name}` : 'it';
  const { name, given } = calls[at];
  const first = literal(given) ?? '';
  const said = name === 'getByRole' ? (called(given) === undefined ? `the ${first}` : quoted(called(given))) : name.startsWith('getBy') ? quoted(first) : first;
  const next = calls[at + 1];
  if (next?.name === 'first' || next?.name === 'last') return `the ${next.name} ${said.replace(/^the /, '')}`;
  if (next?.name === 'nth' && /^\d+$/.test(next.given.trim())) return `${said}, number ${Number(next.given) + 1}`;
  return said;
}

/** A step in plain words. */
export function plain(title) {
  const calls = title.includes('(') ? chain(title) : [];
  if (!calls.length) return title;
  const last = calls.at(-1);
  const given = literal(last.given);
  if (calls[0].name === 'expect') {
    const what = thing(chain(calls[0].given));
    const not = calls.some(call => call.name === 'not');
    if (last.name === 'toBeVisible') return not ? `Don’t see ${what}` : `See ${what}`;
    if (last.name === 'toHaveCount') return `Count ${what}`;
    if (/Screenshot|Snapshot/.test(last.name)) return `Compare ${what}`;
    if (given !== undefined) {
      if (last.name === 'toHaveText' || last.name === 'toHaveValue') return upper(`${what} is ${not ? 'not ' : ''}${quoted(given)}`);
      if (last.name === 'toContainText') return upper(`${what} ${not ? 'is without' : 'has'} ${quoted(given)}`);
      if (last.name === 'toHaveURL') return `The address is ${quoted(given)}`;
      if (last.name === 'toHaveTitle') return `The title is ${quoted(given)}`;
    }
    return last.name.startsWith('toBe') && last.name !== 'toBe' ? upper(`${what} is ${not ? 'not ' : ''}${spaced(last.name.slice(4))}`) : `Check ${what}`;
  }
  const what = thing(calls.slice(0, -1));
  const does = { click: 'Click', tap: 'Tap', dblclick: 'Double-click', hover: 'Point at', check: 'Tick', uncheck: 'Untick' }[last.name];
  if (does) return `${does} ${what}`;
  if (last.name === 'goBack') return 'Go back';
  if (last.name === 'reload') return 'Load the page again';
  if (last.name === 'goto') return `Open ${given === undefined ? 'a page' : quoted(given)}`;
  if (given !== undefined) {
    if (/^(fill|type|pressSequentially)$/.test(last.name)) return given === '' ? `Clear ${what}` : `Type ${quoted(given)}`;
    if (last.name === 'submit') return `Enter ${quoted(given)}`;
    if (last.name === 'press') return `Press ${given}`;
    if (last.name === 'run') return `Run ${quoted(given)}`;
    if (last.name === 'selectOption') return `Choose ${quoted(given)}`;
  }
  if (calls.some(call => finds(call.name))) return `${upper(spaced(last.name))} ${what}`;
  return upper(spaced(last.name)) + (given === undefined ? '' : ` ${quoted(given)}`);
}

/** `button "Pay now" [disabled]` as its role and its name. */
function element(line) {
  const [, role, name] = /^\s*([\w-]+)(?:\s+"((?:[^"\\]|\\.)*)")?/.exec(line) ?? [];
  return { role, name: name?.replace(/\\(.)/g, '$1') };
}

/** The call that says what a step looks for. */
function finder(title) {
  const calls = chain(title);
  return (calls[0]?.name === 'expect' ? chain(calls[0].given) : calls.slice(0, -1)).findLast(call => finds(call.name));
}

/** Why a test failed, in a sentence or two. What stands in “…” is what to look at. */
export function failure({ step, title = '', error, similar = [] }) {
  const lines = error.split('\n').map(line => line.trim());
  const place = step ? `Step ${step}` : 'The test';
  const value = label => lines.find(line => line.startsWith(label))?.slice(label.length).trim().replace(/^(not )?(["'])(.*)\2$/, '$1$3');
  const call = lines.some(line => line.endsWith('no element matches')) && finder(title);
  if (call) {
    const role = call.name === 'getByRole' ? literal(call.given) : undefined;
    const name = role ? called(call.given) : literal(call.given);
    const looks = `${place} looks for ${role ? `the ${role}${name === undefined ? '' : ` ${quoted(name)}`}` : quoted(name ?? '')}.`;
    const closest = similar.map(element).find(closest => closest.name);
    if (!closest) return `${looks} It is not there.`;
    return `${looks} ${closest.role === role ? `The closest is ${quoted(closest.name)}` : `The closest is the ${closest.role} ${quoted(closest.name)}`}.`;
  }
  const calls = chain(title);
  const [expected, received] = [value('Expected:'), value('Received:')];
  const state = calls[0]?.name === 'expect' && /^toBe([A-Z][a-z]\w*)$/.exec(calls.at(-1).name)?.[1];
  // What these expect is in their name.
  if (state && received !== undefined && !calls.at(-1).given) {
    const what = thing(chain(calls[0].given));
    const not = calls.some(call => call.name === 'not');
    if (state === 'Visible') return `${place} ${not ? 'still sees' : 'does not see'} ${what}.`;
    return `${place} finds that ${what} is ${not ? '' : 'not '}${spaced(state)}.`;
  }
  if (expected !== undefined && received !== undefined) return `${place} expects ${expected.startsWith('not ') ? 'not ' : ''}${quoted(expected.replace(/^not /, ''))}. It got ${quoted(received)}.`;
  const first = lines[0].replace(/^\w*Error: /, '');
  const said = (title && first.startsWith(title) ? first.slice(title.length).replace(/^:\s*/, '') : first) || lines[0];
  return said.startsWith('expect(') ? said : upper(said);
}
