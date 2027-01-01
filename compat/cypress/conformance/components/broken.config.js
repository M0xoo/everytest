const { major } = require('../version');
const { project } = require('./project');

module.exports = project('react', '@vitejs/plugin-react', major < 14 ? 'cypress/react18' : 'cypress/react', 'broken');
