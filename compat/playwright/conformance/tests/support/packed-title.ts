import { gzipSync } from 'node:zlib';
import type { Page } from '@playwright/test';

const HEAD = [...gzipSync('')].slice(0, 2);

export const packedTitle = async ({ page }: { page: Page }) => [HEAD, [...gzipSync(await page.title())].slice(0, 2), await page.title()];
