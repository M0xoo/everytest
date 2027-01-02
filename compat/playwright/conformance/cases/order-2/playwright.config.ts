import config from '../order/playwright.config';

export default { ...config, testDir: '../order/tests', shard: { current: 3, total: 4 } };
