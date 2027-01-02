import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  use: { screenshot: 'only-on-failure', androidOptions: { app: 'app/build/asks.apk' } },
});
