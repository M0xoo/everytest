const { major } = require('../version');
const { bundlers, project } = require('./project');

module.exports = project('react', bundlers.withVite('@vitejs/plugin-react'), major < 14 ? 'cypress/react18' : 'cypress/react', 'broken');
