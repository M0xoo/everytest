const { VueLoaderPlugin } = require('vue-loader');
const { bundlers, project } = require('./project');

module.exports = project('vue', bundlers.withWebpack([{ test: /\.vue$/, loader: 'vue-loader' }], [new VueLoaderPlugin()]), 'cypress/vue');
