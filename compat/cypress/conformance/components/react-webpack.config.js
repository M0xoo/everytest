const { major } = require('../version');
const { bundlers, project } = require('./project');

const script = { test: /\.jsx?$/, exclude: /node_modules/, loader: 'babel-loader', options: { presets: [['@babel/preset-react', { runtime: 'automatic' }]] } };
const devServer = { static: 'support', headers: { 'x-own': 'yes' }, proxy: [{ context: ['/effect'], target: 'http://localhost:4600' }] };
module.exports = project('react', bundlers.withWebpack([script], [], { devServer }), major < 14 ? 'cypress/react18' : 'cypress/react');
