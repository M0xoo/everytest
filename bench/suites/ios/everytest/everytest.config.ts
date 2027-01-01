import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 90_000,
  expect: { timeout: 20_000 },
  use: { iosOptions: { app: process.env.APP, udid: process.env.UDID } },
});
