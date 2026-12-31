import { expect, test } from '@playwright/test';

test('a click on something in a button lands on any part of the button', async ({ page }) => {
  await page.setContent(`<button onclick="this.dataset.pressed = event.target.id"><span id="all" style="display: flex; width: 200px"><span id="value" style="pointer-events: none">Everyone</span></span></button>
    <a href="#there"><b id="around" style="display: block"><i id="word" style="pointer-events: none">Go</i></b></a>`);
  await page.locator('#value').click({ timeout: 2000 });
  await expect(page.locator('button')).toHaveAttribute('data-pressed', 'all');
  await page.locator('#word').click({ timeout: 2000 });
  await expect(page).toHaveURL(/#there$/);
});

test('something in a button is disabled with it', async ({ page }) => {
  await page.setContent(`<button disabled><span id="off">Off</span></button><button><span id="on">On</span></button>
    <div role="button" aria-disabled="true"><span id="made">Made</span></div><label id="named">Name <input disabled></label>
    <a href="#there" id="link" aria-disabled="TRUE">Link</a><a id="plain" aria-disabled="true"><span id="word">Link</span></a>
    <div aria-disabled="true"><span id="text">Text</span><button id="within">Within</button></div><fieldset id="group" disabled>Group</fieldset>`);
  for (const id of ['off', 'made', 'named', 'link', 'within']) {
    await expect(page.locator(`#${id}`)).toBeDisabled({ timeout: 1000 });
    expect(await page.locator(`#${id}`).isDisabled()).toBe(true);
    expect(await page.locator(`#${id}`).isEnabled()).toBe(false);
  }
  for (const id of ['on', 'plain', 'word', 'text', 'group']) await expect(page.locator(`#${id}`)).toBeEnabled({ timeout: 1000 });
  const error = await page.locator('#off').click({ timeout: 500 }).catch((error) => error);
  expect(error).toBeInstanceOf(Error);
});

test('something else over a button still covers it', async ({ page }) => {
  await page.setContent(`<button><span id="under">Under</span></button><div style="position: fixed; inset: 0"></div>`);
  const error = await page.locator('#under').click({ timeout: 500 }).catch((error) => error);
  expect(error).toBeInstanceOf(Error);
});
