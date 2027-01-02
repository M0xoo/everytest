// `cypress/react18` of Cypress 13.
import { createRoot } from 'react-dom/client';
import { mounting } from './react.js';

export { getContainerEl, unmount } from './react.js';
export const { mount } = mounting(createRoot);
