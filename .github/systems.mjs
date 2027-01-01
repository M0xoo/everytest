// The systems a workflow runs on, as JSON. GitHub has few Macs, so a pull request gets one only when it changes what is
// named here. All else is tested on a Mac every night, on main. A new crate or plugin counts until it is taken out with `:!`.
// usage: node .github/systems.mjs remote|electron
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

const needsMac = {
  remote: [
    'selftest/remote', '.github/workflows/remote.yml',
    'crates', ...[
      'app-sdk', 'cli', 'cypress', 'language', 'maestro', 'playwright', 'proof', 'sandbox', 'server', 'service-sdk', 'web',
    ].map((name) => `:!crates/${name}`),
    'plugins', ...[
      'android', 'chromium', 'cloud', 'database', 'desktop', 'html', 'ios', 'kafka', 'mail', 'mongodb', 'oauth', 'oidc',
      'rabbitmq', 'redis', 's3', 'sandbox', 'storage', 'terminal',
    ].map((name) => `:!plugins/${name}`),
  ],
  electron: [
    'compat/playwright/electron', 'examples/electron', '.github/workflows/electron.yml',
    'crates/engine/src/native/electron.rs', 'plugins/chromium',
  ],
};
const paths = needsMac[process.argv[2]];
if (!paths) throw new Error(`name one of ${Object.keys(needsMac).join(', ')}`);

// GitHub checks out a pull request merged into main, so the first parent is main.
const changed = () => execFileSync('git', ['diff', '--name-only', 'HEAD^1', 'HEAD', '--', ...paths], { cwd: resolve(import.meta.dirname, '..'), encoding: 'utf8' });
const isMacNeeded = process.env.GITHUB_EVENT_NAME !== 'pull_request' || changed() !== '';
console.log(JSON.stringify(['ubuntu-24.04', ...(isMacNeeded ? ['macos-15'] : [])]));
