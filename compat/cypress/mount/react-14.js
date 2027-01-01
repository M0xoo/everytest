// `cypress/react` of Cypress 14 and later.
import { createRoot } from 'react-dom/client';
import { mounting } from './react.js';

export { getContainerEl } from './react.js';
export const { createMount, makeMountFn, makeUnmountFn, mount } = mounting(createRoot);
