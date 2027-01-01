import { existsSync, mkdirSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';
import { defineConfig } from '@playwright/test';

// As a package manager links the packages of one repository.
const scope = join(__dirname, 'node_modules', '@acme');
mkdirSync(scope, { recursive: true });
if (!existsSync(join(scope, 'lib'))) symlinkSync(join(__dirname, 'packages', 'lib'), join(scope, 'lib'), 'junction');

export default defineConfig({ testDir: './tests' });
