import config from '../shards/playwright.config';

export default { ...config, testDir: '../shards/tests', shard: { current: 4, total: 4 } };
