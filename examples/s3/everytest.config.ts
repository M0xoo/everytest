import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { s3Options: { server: process.env.S3_URL ?? 'versity/versitygw:v1.12.0' } },
});
