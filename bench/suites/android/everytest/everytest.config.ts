import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 90_000,
  expect: { timeout: 20_000 },
  use: { androidOptions: { package: 'com.android.settings', keepData: true } },
});
