import { defineConfig } from 'everytest';

export default defineConfig({
  use: { mongodbOptions: { server: 'mongo:8' } },
});
