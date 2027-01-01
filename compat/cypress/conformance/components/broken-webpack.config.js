const { bundlers, project, reactMount } = require('./project');

const script = { test: /\.jsx?$/, exclude: /node_modules/, loader: 'babel-loader', options: { presets: [['@babel/preset-react', { runtime: 'automatic' }]] } };
module.exports = project('react', bundlers.withWebpack([script]), reactMount, 'broken');
