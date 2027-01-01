// The tests of `notes.spec.ts` for Appium's Mac2 driver. One session for all, and the app starts anew for each test.
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';

const [rival, app, port] = process.argv.slice(2);
const { remote } = await import(pathToFileURL(createRequire(`${rival}/`).resolve('webdriverio')).href);
const only = new RegExp(process.env.ONLY ?? '');
const inWorkbench = /^effect: (double click|context menu|scroll|drag),/;
const environment = { EFFECTS: process.env.EFFECTS ?? '' };
let [bundleId, path] = ['dev.everytest.notes', app];
const start = () => remote({
  hostname: '127.0.0.1',
  port: Number(port),
  logLevel: 'silent',
  waitforTimeout: 2000,
  waitforInterval: 50,
  capabilities: { platformName: 'mac', 'appium:automationName': 'mac2', 'appium:appPath': path, 'appium:bundleId': bundleId, 'appium:environment': environment, 'appium:skipAppKill': false },
});
let driver = await start();
await driver.setTimeout({ implicit: 2000 });

const by = (predicate) => driver.$(`-ios predicate string:${predicate}`);
const button = (name) => by(`elementType == 9 AND (title == '${name}' OR label == '${name}')`);
const title = () => driver.$('~title');
const hasText = async (element, text) => {
  await driver.waitUntil(async () => (await element.getAttribute('value')) === text, { timeoutMsg: `expected ${text}` });
};
const text = (shown) => by(`elementType == 48 AND value == '${shown}'`);

const tests = {
  'writes a note': async () => {
    await title().setValue('Buy milk');
    await hasText(title(), 'Buy milk');
    await button('Add').click();
    await text('Buy milk').waitForExist();
    await hasText(driver.$('~summary'), '1 notes, yellow, size 12');
  },
  'pins a note': async () => {
    const pinned = by("elementType == 12 AND label == 'Pinned'");
    await pinned.click();
    await hasText(pinned, '1');
    await title().setValue('Important');
    await button('Add').click();
    await text('📌 Important').waitForExist();
  },
  'chooses a color': async () => {
    await by('elementType == 14').click();
    await by("elementType == 54 AND title == 'Blue'").click();
    await hasText(driver.$('~summary'), '0 notes, blue, size 12');
  },
  'deletes all from the menu bar': async () => {
    await title().setValue('Old');
    await button('Add').click();
    await text('Old').waitForExist();
    await by("elementType == 56 AND title == 'Edit'").click();
    await by("elementType == 54 AND title == 'Delete All…'").click();
    await button('Delete').click();
    await driver.setTimeout({ implicit: 0 });
    await text('Old').waitForExist({ reverse: true });
    await driver.setTimeout({ implicit: 2000 });
  },
  'must fail: a wrong count': async () => {
    await title().setValue('One');
    await button('Add').click();
    await hasText(driver.$('~summary'), '2 notes, yellow, size 12');
  },
  'must fail: a button that is not there': async () => {
    await driver.setTimeout({ implicit: 0 });
    await button('Archive').click().finally(() => driver.setTimeout({ implicit: 2000 }));
  },
};

const asked = (command, element, more) => driver.execute(`macos: ${command}`, { elementId: element.elementId, ...more });
// Asked for the field again, it would choose what is in it and write over that.
const write = (text, time) => (time ? driver.execute('macos: keys', { keys: [...text] }) : title().addValue(text));
const actions = {
  click: () => by("elementType == 12 AND label == 'Pinned'").click(),
  choose: async (time) => {
    await by('elementType == 14').click();
    await by(`elementType == 54 AND title == '${['Blue', 'Green'][time]}'`).click();
  },
  type: (time) => write('ab c', time),
  fill: () => title().setValue('Paint'),
  key: async (time) => {
    await write('ab', time);
    await driver.execute('macos: keys', { keys: ['XCUIKeyboardKeyDelete'] });
  },
  menu: async () => {
    await by("elementType == 56 AND title == 'Edit'").click();
    await by("elementType == 54 AND title == 'Delete All…'").click();
    await button('Delete').click();
  },
  'double click': async () => asked('doubleClick', await text('Tool 2').getElement()),
  'context menu': async () => {
    await asked('rightClick', await text('Tool 3').getElement());
    await by("elementType == 54 AND title == 'Lend out'").click();
  },
  scroll: async (time) => asked('scroll', await driver.$('~tools').getElement(), { deltaX: 0, deltaY: [-10000, 10000][time] }),
  drag: async () => {
    const area = async (name) => driver.getElementRect((await text(name).getElement()).elementId);
    const [card, tray] = [await area('Card'), await area('Tray')];
    const [startX, startY] = [card.x + card.width / 2, card.y + card.height / 2];
    await driver.execute('macos: clickAndDrag', { startX, startY, endX: tray.x + tray.width / 2, endY: tray.y + tray.height + 10, duration: 0.1 });
  },
};
for (const [action, act] of Object.entries(actions)) {
  // as in effects.spec.ts
  const settled = () => new Promise((done) => setTimeout(done, 300));
  tests[`effect: ${action}, once`] = () => act(0).then(settled);
  tests[`effect: ${action}, twice`] = () => act(0).then(() => act(1)).then(settled);
}

let isFirst = true;
for (const [name, run] of Object.entries(tests).filter(([name]) => only.test(name))) {
  if (inWorkbench.test(name) && path === app) {
    await driver.deleteSession();
    [bundleId, path] = ['dev.everytest.workbench', app.replace('Notes.app', 'Workbench.app')];
    driver = await start();
    await driver.setTimeout({ implicit: 2000 });
  } else if (!isFirst) {
    await driver.execute('macos: terminateApp', { bundleId });
    await driver.execute('macos: launchApp', { path, environment });
  }
  isFirst = false;
  const began = performance.now();
  const outcome = await run().then(() => 'pass', (error) => `fail ${String(error.message).split('\n')[0].slice(0, 90)}`);
  console.log(`${outcome.split(' ')[0]}\t${Math.round(performance.now() - began)}\t${name}\t${outcome.slice(5)}`);
}
await driver.deleteSession();
