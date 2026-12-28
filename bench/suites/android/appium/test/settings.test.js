import assert from 'node:assert/strict';
import { aSwitch, className, driver, scrolledTo, text, textStarting, usePhone } from './phone.js';

describe('settings', () => {
  usePhone();

  it('shows the settings', async () => {
    await text('Network & internet').waitForDisplayed();
    assert.equal(await driver.getCurrentActivity(), '.Settings');
  });

  it('scrolls to what is further down', async () => {
    await scrolledTo('System').click();
    await text('Date & time').waitForDisplayed();
  });

  it('searches', async () => {
    await textStarting('Search settings').click();
    const field = className('android.widget.EditText');
    await field.setValue('dark theme');
    assert.equal(await field.getText(), 'dark theme');
  });

  it('comes back from a screen', async () => {
    await text('Network & internet').click();
    await text('Airplane mode').waitForDisplayed();
    await driver.back();
    await text('Airplane mode').waitForDisplayed({ reverse: true });
  });

  it('finds a switch', async () => {
    await text('Network & internet').click();
    await aSwitch().waitForDisplayed();
  });
});
