import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  use: { androidOptions: { app: 'app/build/asks.apk' } },
});
