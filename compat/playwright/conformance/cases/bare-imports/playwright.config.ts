import { defineConfig } from '@playwright/test';
import './variables';
import './variables.cjs';

export default defineConfig({ testDir: './tests', metadata: { greeting: process.env.GREETING } });
