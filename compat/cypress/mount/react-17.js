// `cypress/react` of Cypress 13, for React 17 and older.
import { render, unmountComponentAtNode } from 'react-dom';
import { mounting } from './react.js';

export { getContainerEl, mountHook, unmount } from './react.js';
export const { createMount, makeMountFn, makeUnmountFn, mount } = mounting((root) => ({ render: (element) => render(element, root), unmount: () => unmountComponentAtNode(root) }));
