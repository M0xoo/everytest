const { bundlers, project, reactMount } = require('./project');

module.exports = project('react', bundlers.withVite('@vitejs/plugin-react'), reactMount, 'broken');
