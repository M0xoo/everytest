// The tests of `notes.spec.ts` and `lists.spec.ts` for WinAppDriver, which Appium's Windows driver passes everything on to. Asked directly, it is faster.
// usage: ONLY=<pattern> node winappdriver.mjs <folder of the apps> <port>
const [folder, port] = process.argv.slice(2);
const PATIENCE = 2000;
const pause = (time) => new Promise((done) => setTimeout(done, time));

const ask = async (method, path, body) => {
  const answer = await fetch(`http://127.0.0.1:${port}${path}`, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body && JSON.stringify(body),
  });
  const said = await answer.json().catch(() => ({}));
  if (!answer.ok || said.status) throw new Error(said.value?.message ?? `${method} ${path}: ${answer.status}`);
  return said;
};
const until = async (what, is) => {
  for (const end = performance.now() + PATIENCE; ; await pause(50)) {
    if (await is().catch(() => false)) return;
    if (performance.now() > end) throw new Error(`waited for ${what}`);
  }
};

let session;
const element = async (using, value) => {
  const { value: found } = await ask('POST', `${session}/element`, { using, value });
  const at = `${session}/element/${found.ELEMENT ?? Object.values(found)[0]}`;
  return {
    click: () => ask('POST', `${at}/click`, {}),
    point: (place) => ask('POST', `${session}/moveto`, { element: at.split('/').at(-1), ...place }),
    size: async () => (await ask('GET', `${at}/size`)).value,
    clear: () => ask('POST', `${at}/clear`, {}),
    isShown: async () => (await ask('GET', `${at}/displayed`)).value === true,
    type: (text) => ask('POST', `${at}/value`, { value: [...text] }),
    text: async () => (await ask('GET', `${at}/text`)).value,
    isSelected: async () => (await ask('GET', `${at}/selected`)).value === true,
    isOn: async () => (await ask('GET', `${at}/attribute/Toggle.ToggleState`)).value === '1',
  };
};
const patiently = async (using, value) => {
  let found;
  await until(value, async () => (found = await element(using, value)));
  return found;
};
const id = (value) => patiently('accessibility id', value);
const name = (value) => patiently('name', value);
const mouse = (action, body = {}) => ask('POST', `${session}/${action}`, body);
// It has no wheel, and keys would choose other rows on the way, so the scroll bar is clicked. That of WPF has no buttons to find, only
// a place: beside its slider, above the arrow at its end.
const page = async (down) => {
  const bar = await element('accessibility id', down ? 'DownPageButton' : 'UpPageButton').catch(() => undefined);
  if (bar) return bar.click();
  const list = await element('class name', 'ListBox');
  const { width, height } = await list.size();
  await list.point({ xoffset: width - 9, yoffset: down ? height - 21 : 21 });
  return mouse('click', { button: 0 });
};
const scrollTo = async (row) => {
  for (let pages = 0; pages < 60; pages++) {
    const found = await element('name', row).catch(() => undefined);
    if (await found?.isShown()) return found;
    await page(true);
  }
  throw new Error(`no ${row} in sight`);
};
const scrollToEnd = async (down) => {
  for (let pages = 0; pages < 60; pages++) if (await page(down).then(() => false, () => true)) return;
};
const hasText = async (field, text) => until(text, async () => (await field.text()) === text);

const tests = {
  'writes a note': async () => {
    const title = await id('title');
    await title.type('Buy milk');
    await hasText(title, 'Buy milk');
    await (await name('Add')).click();
    await name('Buy milk');
    await hasText(await id('summary'), '1 notes, yellow, size 12');
  },
  'pins a note': async () => {
    const pinned = await name('Pinned');
    await pinned.click();
    await until('Pinned', pinned.isOn);
    await (await id('title')).type('Important');
    await (await name('Add')).click();
    await name('📌 Important');
  },
  'chooses a color': async () => {
    // What a click on it opens is not found, so it is told by its first letter.
    await (await id('color')).type('b');
    await hasText(await id('summary'), '0 notes, blue, size 12');
  },
  'deletes all from the menu bar': async () => {
    await (await id('title')).type('Old');
    await (await name('Add')).click();
    await name('Old');
    await (await name('Edit')).click();
    await (await name('Delete All…')).click();
    await (await name('OK')).click();
    await until('Old to go', () => element('name', 'Old').then(() => false, () => true));
  },
  'long: chooses from a table': async () => {
    await (await name('Tools')).click();
    await (await name('Tool 2')).click();
    await hasText(await id('status'), 'Chose Tool 2');
    await (await scrollTo('Tool 150')).click();
    await hasText(await id('status'), 'Chose Tool 150');
    await (await name('Weight')).click();
    await hasText(await id('status'), 'Sorted by Weight');
  },
  'long: scrolls a list': async () => {
    const part = await scrollTo('Part 90');
    await part.click();
    await until('Part 90', part.isSelected);
  },
  'must fail: a wrong count': async () => {
    await (await id('title')).type('One');
    await (await name('Add')).click();
    await hasText(await id('summary'), '2 notes, yellow, size 12');
  },
  'must fail: a button that is not there': async () => {
    await (await name('Archive')).click();
  },
};

const actions = {
  click: async () => (await name('Pinned')).click(),
  'double click': async () => {
    await (await name('Idea 3')).point();
    await mouse('doubleclick');
  },
  'context menu': async () => {
    await (await name('Idea 3')).point();
    await mouse('click', { button: 2 });
    await (await name('Copy note')).click();
  },
  choose: async (time) => (await id('color')).type('bg'[time]),
  type: async () => (await id('title')).type('ab c'),
  fill: async () => {
    const title = await id('title');
    await title.clear();
    await title.type('Paint');
  },
  key: async () => {
    const title = await id('title');
    await title.type('ab');
    await title.type('\uE003');
  },
  slide: async (time) => (await id('size')).type(['\uE010', '\uE011'][time]),
  menu: async () => {
    await (await name('Edit')).click();
    await (await name('Delete All…')).click();
    await (await name('OK')).click();
  },
  scroll: (time) => scrollToEnd(!time),
  drag: async (time) => {
    if (!time) await (await name('Tray')).click();
    await (await name('Card')).point();
    await mouse('buttondown');
    await mouse('moveto', { xoffset: [130, -130][time], yoffset: 0 });
    await mouse('buttonup');
  },
};
for (const [action, act] of Object.entries(actions)) {
  tests[`effect: ${action}, once`] = () => act(0);
  tests[`effect: ${action}, twice`] = () => act(0).then(() => act(1));
}

const APPS = { 'effect: drag, once': 'Workbench', 'effect: drag, twice': 'Workbench', 'long: chooses from a table': 'Workbench', 'long: scrolls a list': 'Order' };
const only = new RegExp(process.env.ONLY ?? '');
for (const [title, run] of Object.entries(tests).filter(([title]) => only.test(title))) {
  const app = `${folder}\\${APPS[title] ?? 'Notes'}.exe`;
  const start = performance.now();
  const { sessionId, value } = await ask('POST', '/session', { desiredCapabilities: { platformName: 'Windows', deviceName: 'WindowsPC', app } });
  session = `/session/${sessionId ?? value.sessionId}`;
  const outcome = await run().then(() => 'pass', (error) => `fail ${error.message.split('\n')[0].slice(0, 90)}`);
  await ask('DELETE', session);
  console.log(`${outcome.split(' ')[0]}\t${Math.round(performance.now() - start)}\t${title}\t${outcome.slice(5)}`);
}
