import config from '../shards/playwright.config';

export default { ...config, testDir: '../shards/tests', shard: { current: 3, total: 4 } };
