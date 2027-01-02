// The projects with component tests: a folder, a config in it, and the file that tells what `mount` does.
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';

const { major } = createRequire(import.meta.url)('./version.js');
const made = (name, effects, folder = 'components', config = `${name}.config.js`) => ({ name, folder, config, effects });

export const PROJECTS = [
  made('react', 'react/effects.cy.jsx'),
  made('vue', 'vue/effects.cy.js'),
  made('broken'),
  made('react-webpack', 'react/effects.cy.jsx'),
  made('vue-webpack', 'vue/effects.cy.js'),
  made('broken-webpack'),
  made('react-server', 'react/effects.cy.jsx'),
  made('next', 'parts/effects.cy.tsx', 'next', 'cypress.config.ts'),
  made('next-given', undefined, 'next', 'given.config.ts'),
  // Only Cypress 13 knows these. `older.mjs` puts their packages there.
  ...(major === 13 ? [made('react-17', 'react/effects.cy.jsx', 'react-17', 'react.config.js'), made('create-react-app', 'src/effects.cy.jsx', 'create-react-app', 'cypress.config.js')] : []),
];
for (const { folder } of PROJECTS) if (!existsSync(new URL(folder, import.meta.url))) throw new Error(`${folder} is missing: node older.mjs`);
