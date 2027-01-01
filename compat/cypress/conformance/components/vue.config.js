const { bundlers, project } = require('./project');

module.exports = project('vue', bundlers.withVite('@vitejs/plugin-vue'), 'cypress/vue');
