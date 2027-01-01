const { major } = require('../version');
const { bundlers, project } = require('./project');

const script = { test: /\.jsx?$/, exclude: /node_modules/, loader: 'babel-loader', options: { presets: [['@babel/preset-react', { runtime: 'automatic' }]] } };
module.exports = project('react', bundlers.withWebpack([script]), major < 14 ? 'cypress/react18' : 'cypress/react', 'broken');
