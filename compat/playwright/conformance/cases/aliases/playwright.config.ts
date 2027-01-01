import { defineConfig } from '@playwright/test';
import { timeout } from '@/settings';

export default defineConfig({ testDir: './tests', timeout });
