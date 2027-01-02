import { defineConfig } from 'everytest';

export default defineConfig({
  use: { s3Options: { server: 'versity/versitygw:v1.12.0' } },
});
