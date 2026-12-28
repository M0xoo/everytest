// The tests of `notes.spec.ts` for WinAppDriver, which Appium's Windows driver passes everything on to. Asked directly, it is faster.
// usage: node winappdriver.mjs <app> <port>
const [app, port] = process.argv.slice(2);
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
    type: (text) => ask('POST', `${at}/value`, { value: [...text] }),
    text: async () => (await ask('GET', `${at}/text`)).value,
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
    await (await id('color')).click();
    await (await name('Blue')).click();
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
  'must fail: a wrong count': async () => {
    await (await id('title')).type('One');
    await (await name('Add')).click();
    await hasText(await id('summary'), '2 notes, yellow, size 12');
  },
  'must fail: a button that is not there': async () => {
    await (await name('Archive')).click();
  },
};

for (const [title, run] of Object.entries(tests)) {
  const start = performance.now();
  const { sessionId, value } = await ask('POST', '/session', { desiredCapabilities: { platformName: 'Windows', deviceName: 'WindowsPC', app } });
  session = `/session/${sessionId ?? value.sessionId}`;
  const outcome = await run().then(() => 'pass', (error) => `fail ${error.message.split('\n')[0].slice(0, 90)}`);
  await ask('DELETE', session);
  console.log(`${outcome.split(' ')[0]}\t${Math.round(performance.now() - start)}\t${title}\t${outcome.slice(5)}`);
}
