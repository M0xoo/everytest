// What the browser is told for each key, as on an American keyboard.
export const MODIFIERS = { Alt: 1, Control: 2, Meta: 4, ControlOrMeta: 4, Shift: 8 };
const NAMED = {
  Enter: [13, 'Enter', '\r'], Tab: [9, 'Tab'], Escape: [27, 'Escape'], Backspace: [8, 'Backspace', , 'deleteBackward'], Delete: [46, 'Delete', , 'deleteForward'],
  ArrowLeft: [37, 'ArrowLeft', , 'moveLeft'], ArrowUp: [38, 'ArrowUp', , 'moveUp'], ArrowRight: [39, 'ArrowRight', , 'moveRight'], ArrowDown: [40, 'ArrowDown', , 'moveDown'],
  Home: [36, 'Home'], End: [35, 'End'], PageUp: [33, 'PageUp'], PageDown: [34, 'PageDown'], Insert: [45, 'Insert'], Space: [32, 'Space', ' '],
  Shift: [16, 'ShiftLeft'], Control: [17, 'ControlLeft'], Alt: [18, 'AltLeft'], Meta: [91, 'MetaLeft'],
  ...Object.fromEntries(Array.from({ length: 12 }, (_, at) => [`F${at + 1}`, [112 + at, `F${at + 1}`]])),
};
const SIGNS = { ';:': [186, 'Semicolon'], '=+': [187, 'Equal'], ',<': [188, 'Comma'], '-_': [189, 'Minus'], '.>': [190, 'Period'], '/?': [191, 'Slash'], '`~': [192, 'Backquote'], '[{': [219, 'BracketLeft'], '\\|': [220, 'Backslash'], ']}': [221, 'BracketRight'], "'\"": [222, 'Quote'] };
// Shortcuts that a Mac gives to the program, which a page without a window does not get.
const SHORTCUTS = { a: 'selectAll', c: 'copy', x: 'cut', v: 'paste', z: 'undo' };

export function keyFor(name, held) {
  const command = held & (MODIFIERS.Meta | MODIFIERS.Control);
  const make = (key, windowsVirtualKeyCode, code, text, does) => ({ key, code, windowsVirtualKeyCode, text: command ? undefined : text, commands: does && !command ? [does.startsWith('move') && held & MODIFIERS.Shift ? `${does}AndModifySelection` : does] : undefined });
  if (NAMED[name]) return make(name === 'Space' ? ' ' : name, ...NAMED[name]);
  if (name === ' ') return make(' ', 32, 'Space', ' ');
  if (name === '\n' || name === '\r') return make('Enter', ...NAMED.Enter);
  if (name.startsWith('Key') && name.length === 4) name = name[3].toLowerCase();
  if (/^[a-z]$/i.test(name)) {
    const key = held & MODIFIERS.Shift ? name.toUpperCase() : name;
    const made = make(key, name.toUpperCase().charCodeAt(0), `Key${name.toUpperCase()}`, key);
    return held & MODIFIERS.Meta && SHORTCUTS[name.toLowerCase()] ? { ...made, commands: [SHORTCUTS[name.toLowerCase()]] } : made;
  }
  const digit = /^\d$/.test(name) ? Number(name) : ')!@#$%^&*('.indexOf(name);
  if (name.length === 1 && digit >= 0) return make(name, 48 + digit, `Digit${digit}`, name);
  const sign = name.length === 1 && Object.keys(SIGNS).find(pair => pair.includes(name));
  return sign ? make(name, ...SIGNS[sign], name) : null;
}
