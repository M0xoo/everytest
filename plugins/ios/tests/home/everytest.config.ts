import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  timeout: 300_000,
  use: { iosOptions: { bundleId: 'com.apple.Preferences' } },
});
