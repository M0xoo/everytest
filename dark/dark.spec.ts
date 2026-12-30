import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'everytest';

const app = 'dev.everytest.effects';
const phone = process.env.PHONE!;
const simctl = (action: string, ...given: string[]) => execFileSync('xcrun', ['simctl', action, phone, ...given], { encoding: 'utf8' }).trim();
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function look(of: string) {
  for (const after of [1, 4, 10]) {
    await sleep(after === 1 ? 1000 : after === 4 ? 3000 : 6000);
    const told = JSON.parse(readFileSync(join(simctl('get_app_container', app, 'data'), 'Documents/told.json'), 'utf8'));
    console.log(`SEEN ${of}, after ${after} s: phone ${simctl('ui', 'appearance')}, was dark ${told['was dark']}, styles ${JSON.stringify(told.styles)}`);
  }
  execFileSync('xcrun', ['simctl', 'io', phone, 'screenshot', `${process.env.SHOTS}/${of.replaceAll(' ', '-')}.png`]);
}

test.beforeEach(() => simctl('ui', 'appearance', 'light'));

test('app by us, dark by simctl', async ({ ios }) => {
  await look('1 light, app by us');
  simctl('ui', 'appearance', 'dark');
  await look('1 dark by simctl, app by us');
});

test('app by us, dark by us', async ({ ios }) => {
  await ios.setColorScheme('dark');
  await look('2 dark by us at once');
  await ios.launch();
  await look('2 started in the dark by us');
});

test('app by simctl, dark by simctl', async ({ ios }) => {
  simctl('terminate', app);
  simctl('launch', app);
  await sleep(3000);
  simctl('ui', 'appearance', 'dark');
  await look('3 both by simctl while we hold the phone');
});
