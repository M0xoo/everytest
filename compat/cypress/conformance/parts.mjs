// What a run compares: PART=tests, PART=getby or PART=components, and all of it without one.
import { globSync } from 'node:fs';
import versions from './version.js';

const { PART } = process.env;
const GETBY = 'cypress/e2e/getby.cy.js';
const all = globSync('cypress/e2e/*.cy.*', { cwd: import.meta.dirname }).map((file) => file.replaceAll('\\', '/')).sort();

export const HAS_TESTS = !PART || PART === 'tests';
export const HAS_COMPONENTS = !PART || PART === 'components';
/** In Cypress 16 `getBy` takes longer than all others together. Those before it do not have it, and leave its tests out. */
export const FILES = PART === 'getby' ? [GETBY] : PART === 'tests' && versions.major === 16 ? all.filter((file) => file !== GETBY) : HAS_TESTS ? all : [];
export const isCompared = (name, components) => (components.some((one) => name.startsWith(`${one.name}: `)) ? HAS_COMPONENTS : name.startsWith('getby.cy.js › ') ? FILES.includes(GETBY) : HAS_TESTS);
