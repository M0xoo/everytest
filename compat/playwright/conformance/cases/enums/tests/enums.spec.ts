import { expect, test } from '@playwright/test';
import { Shelf, Shop, Size } from '../sizes';

enum Color { Red = 1, Blue }

test('files may hold more than types', () => {
  expect([Size.Small, Size[0], Size.Large, Color.Blue, Color[1], Shop.name]).toEqual([0, 'Small', 'large', 2, 'Red', 'Corner']);
  expect(new Shelf(Size.Large).told()).toBe('2 large');
});

test('lines stay where they are', () => {
  expect(test.info().line).toBe(11);
});
