import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 30_000,
  use: { androidOptions: { package: 'com.android.settings', keepData: true } },
});
