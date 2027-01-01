import { join } from 'node:path';
import { defineConfig } from 'cypress';
import config from './cypress.config';

export default defineConfig({
  ...config,
  component: {
    ...config.component!,
    specPattern: 'given/*.cy.tsx',
    devServer: {
      framework: 'next',
      bundler: 'webpack',
      webpackConfig: {
        resolve: { alias: { 'the-word': join(__dirname, 'given/word.ts') } },
        plugins: [{ apply: (compiler: any) => new compiler.webpack.DefinePlugin({ __GIVEN__: '"given"' }).apply(compiler) }],
      },
    },
  },
});
