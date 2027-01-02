import config from './long.config';

export default { ...config, fullyParallel: true, webServer: [config.webServer, { command: 'node load.mjs', url: 'http://127.0.0.1:4198' }] };
