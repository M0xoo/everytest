import { test, expect } from '@playwright/test';

const FORM = `
  <img id="picture" class="big  round" alt="A cat" aria-describedby="more">
  <p id="more">It <b>sleeps</b></p>
  <select multiple id="many"><option value="1" selected>One</option><option value="2">Two</option><option value="3" selected>Three</option></select>
  <button title="Saves it">Save</button><button aria-description="Undoes it">Undo</button>
  <input aria-invalid="true" aria-errormessage="more"><input required>
  <ul><li class="a b">1</li><li class="b c">2</li></ul>`;

test.beforeEach(async ({ page }) => {
  await page.goto('/form');
  await page.evaluate((html) => (document.body.innerHTML = html), FORM);
});

test('properties of elements', async ({ page }) => {
  const picture = page.locator('#picture');
  await expect(picture).toHaveJSProperty('alt', 'A cat');
  await expect(picture).not.toHaveJSProperty('alt', 'A dog');
  await expect(picture).toHaveJSProperty('missing', undefined);
  await page.evaluate(() => setTimeout(() => ((document.querySelector('#picture') as any).own = { a: { b: [1] } }), 100));
  await expect(picture).toHaveJSProperty('own', { a: { b: [1] } });
  await expect(picture).toHaveJSProperty('own.a.b', [1]);
  const error = await expect(picture).toHaveJSProperty('alt', 'A dog', { timeout: 100 }).catch((caught) => caught.message);
  expect(error).toContain('dog');
  expect(error).toContain('cat');
});

test('classes', async ({ page }) => {
  await expect(page.locator('#picture')).toContainClass('round');
  await expect(page.locator('#picture')).toContainClass('round big');
  await expect(page.locator('#picture')).not.toContainClass('rou');
  await expect(page.locator('li')).toContainClass(['a', 'b']);
  await expect(page.locator('li')).not.toContainClass(['a', 'a']);
});

test('chosen options', async ({ page }) => {
  await expect(page.locator('#many')).toHaveValues(['1', /3/]);
  await expect(page.locator('#many')).not.toHaveValues(['1']);
});

test('descriptions and complaints', async ({ page }) => {
  await expect(page.locator('#picture')).toHaveAccessibleDescription('It sleeps');
  await expect(page.getByRole('button', { name: 'Save' })).toHaveAccessibleDescription(/saves/i);
  await expect(page.getByRole('button', { name: 'Undo' })).toHaveAccessibleDescription('Undoes it');
  await expect(page.locator('input').first()).toHaveAccessibleErrorMessage('It sleeps');
  await expect(page.locator('input').last()).toHaveAccessibleErrorMessage('');
});

test('instances', () => {
  class Animal {}
  class Cat extends Animal {}
  expect(new Cat()).toBeInstanceOf(Animal);
  expect(new Animal()).not.toBeInstanceOf(Cat);
  expect(new Date(0)).toBeInstanceOf(Date);
  expect(new TypeError('x')).toBeInstanceOf(Error);
});
