import { defineConfig } from '@playwright/test';

export default defineConfig<{ mine: string }>({
  use: { baseURL: 'http://config', mine: 'config' },
});
