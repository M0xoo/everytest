import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { defineConfig } from '@playwright/test';

const folder = join(__dirname, 'node_modules/shown-late');
mkdirSync(folder, { recursive: true });
writeFileSync(join(folder, 'package.json'), '{ "name": "shown-late", "main": "index.js" }');
writeFileSync(join(folder, 'index.js'), "for (const name of ['one', 'two']) module.exports[name] = () => name;");

export default defineConfig({ testDir: './tests' });
