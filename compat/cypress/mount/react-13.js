// `cypress/react18` of Cypress 13.
import { createRoot } from 'react-dom/client';
import { mounting } from './react.js';

export { getContainerEl } from './react.js';
export const { mount, unmount } = mounting(createRoot);
