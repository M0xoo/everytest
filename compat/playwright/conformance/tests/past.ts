import type { Page } from '@playwright/test';

export const asked = async (page: Page) => (await page.requests()).map((request) => new URL(request.url()).pathname);
