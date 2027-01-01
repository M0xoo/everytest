import { called, field, restart } from './phone.js';

describe('shopping', () => {
  it('adds an item', async () => {
    await field().setValue('Milk');
    await called('Add').click();
    await called('Milk').waitForDisplayed();
    await called('Add').waitForEnabled({ reverse: true });
  });

  it('keeps an item after a restart', async () => {
    await field().setValue('Bread');
    await called('Add').click();
    await called('Bread').waitForDisplayed();
    await restart();
    await called('Bread').waitForDisplayed();
  });

  it('marks an item as urgent', async () => {
    await called('Urgent').click();
    await called('Not urgent').waitForDisplayed();
    await field().setValue('Eggs');
    await called('Add').click();
    await called('Eggs!').waitForDisplayed();
  });

  it('scrolls to what is further down', async () => {
    await called('Idea 25').scrollIntoView();
    await called('Idea 25').click();
    await called('About idea 25').waitForDisplayed();
  });

  it('comes back from a screen', async () => {
    await called('Idea 1').click();
    await called('About idea 1').waitForDisplayed();
    await called('Done').click();
    await called('About idea 1').waitForDisplayed({ reverse: true });
  });
});
