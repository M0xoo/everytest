import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { storageOptions: { server: process.env.STORAGE_URL ?? 'versity/versitygw:v1.12.0' } },
});
