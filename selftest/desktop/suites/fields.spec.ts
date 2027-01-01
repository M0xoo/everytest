import { test } from 'everytest';

test.use({ desktopOptions: { app: '../../../examples/desktop/app/build/Workbench.app' } });
const given = process.env.GIVEN!;

test('fills a field that is not ready', ({ desktop }) => desktop.getByPlaceholder('Customer').fill(given));
test('fills a password field that is not ready', ({ desktop }) => desktop.getByPlaceholder('Password').fill(given));
test('fills a field that is not there', ({ desktop }) => desktop.getByPlaceholder('Street').fill(given));
