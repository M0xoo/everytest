module.exports = (phase) => ({
  env: { OF_THE_CONFIG: 'from next.config', PHASE: phase },
  webpack(config, { webpack, dev, isServer }) {
    config.plugins.push(new webpack.DefinePlugin({ __BUILT__: JSON.stringify({ dev, isServer }) }));
    return config;
  },
});
