import { defineConfig } from '@playwright/test';

export default defineConfig<{ mine: string; late: string }>({
  use: { baseURL: 'http://config', mine: 'config', late: 'config' },
});
