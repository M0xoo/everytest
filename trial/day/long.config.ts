import config from './playwright.config';

export default { ...config, testDir: './long', timeout: 30_000 };
