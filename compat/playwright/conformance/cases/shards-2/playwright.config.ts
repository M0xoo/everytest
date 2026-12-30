import config from '../shards/playwright.config';

export default { ...config, testDir: '../shards/tests', shard: { current: 2, total: 4 } };
