const { readFileSync } = require('node:fs');
const { join } = require('node:path');

const { version } = JSON.parse(readFileSync(join(__dirname, 'node_modules/cypress/package.json'), 'utf8'));
module.exports = { version, major: Number(version.split('.')[0]) };
