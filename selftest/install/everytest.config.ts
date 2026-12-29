import { defineConfig } from 'everytest';

// Tries what target/dist has, as `scripts/release/build.sh`, `checksums.sh` and `npm/build.mjs` leave it.
export const port = 48613;

export default defineConfig({
  timeout: 60_000,
  outputDir: '.everytest/results',
  webServer: { command: `node server.mjs ${port}`, url: `http://localhost:${port}/everytest`, reuseExistingServer: true },
  use: { terminalOptions: { columns: 160 } },
});
