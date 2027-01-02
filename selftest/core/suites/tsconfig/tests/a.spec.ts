import { writeFileSync } from 'node:fs';
import { test } from '@playwright/test';
import { place } from '@/place';

test('takes a name', () => writeFileSync(`${process.env.PLACES}/takes`, place));
