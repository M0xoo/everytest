import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 30_000,
  use: { iosOptions: { app: 'app/build/Shopping.app' } },
});
