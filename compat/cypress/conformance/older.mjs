// Puts the projects there that only Cypress 13 knows, with packages that cannot be next to those of the others.
import { execFileSync } from 'node:child_process';
import { cpSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import versions from './version.js';

// `cypress/react` takes the React that is next to it.
const cypress = `cypress@${versions.version}`;
const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const install = (folder, ...packages) => execFileSync('npm', ['install', '--prefix', here(folder), '--ignore-scripts', '--no-audit', '--no-fund', '--no-package-lock', ...packages], { stdio: 'inherit', shell: process.platform === 'win32' });

cpSync(here('components'), here('react-17'), { recursive: true });
install('react-17', 'react@17.0.2', 'react-dom@17.0.2', cypress);
install('create-react-app', cypress);
