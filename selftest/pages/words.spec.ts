// The code of a step in plain words.
import { failure, plain } from '../../crates/server/web/words.js';
import { expect, test } from './shop';

test('says what a step does', () => {
  const said = {
    "page.goto('/')": 'Open “/”',
    "page.getByRole('button', { name: 'Add to cart' }).click()": 'Click “Add to cart”',
    "page.getByRole('listitem').nth(2).click()": 'Click the listitem, number 3',
    "page.getByLabel('Email').fill('a@b.example')": 'Type “a@b.example”',
    "expect(page.getByText('Order placed')).toBeVisible()": 'See “Order placed”',
    "expect(page.getByText('Order placed')).not.toBeVisible()": 'Don’t see “Order placed”',
    'signs in': 'signs in',
    'broken (': 'broken (',
  };
  expect(Object.fromEntries(Object.keys(said).map(title => [title, plain(title)]))).toEqual(said);
});

test('says why a step failed', () => {
  const title = "page.getByRole('button', { name: 'Place order' }).click()";
  const error = 'Timeout 5000ms exceeded.\n  no element matches';
  expect(failure({ step: 5, title, error, similar: ['button "Pay now"'] })).toBe('Step 5 looks for the button “Place order”. The closest is “Pay now”.');
  expect(failure({ step: 5, title, error, similar: ['link "Pay \\"now\\""'] })).toBe('Step 5 looks for the button “Place order”. The closest is the link “Pay "now"”.');
  expect(failure({ step: 5, title, error })).toBe('Step 5 looks for the button “Place order”. It is not there.');
  expect(failure({ error: 'Error: no such file\n    at a.ts:1' })).toBe('No such file');
});
