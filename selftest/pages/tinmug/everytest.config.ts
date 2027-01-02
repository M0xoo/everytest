import { defineConfig } from 'everytest';

const address = `http://127.0.0.1:${process.env.PORT}`;

export default defineConfig({
  use: { baseURL: address, viewport: { width: 1280, height: 800 } },
  webServer: { command: 'node shop.mjs', url: address },
  workers: 3,
  fullyParallel: true,
});
