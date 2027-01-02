const { bundlers, project, reactMount } = require('./project');

module.exports = project('react', bundlers.withServer('@vitejs/plugin-react'), reactMount);
