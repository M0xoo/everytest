import { defineConfig } from 'everytest';

export default defineConfig({
  // an emulator without a graphics card can take many seconds to open a screen
  timeout: 90_000,
  expect: { timeout: 20_000 },
  use: { androidOptions: { package: 'com.android.settings', keepData: true } },
});
