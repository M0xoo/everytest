// `mount` for React, as test files import it from `cypress/react`. How a root is made depends on the version of React.
import { createElement, Fragment, StrictMode } from 'react';
import { gone, isOld, refuseStyles } from './gone.js';

const ROOT = '[data-cy-root]';

export const getContainerEl = () => {
  const found = document.querySelector(ROOT);
  if (found) return found;
  throw new Error(`No element found that matches selector ${ROOT}. Please add a root element with data-cy-root attribute to your "component-index.html" file so that Cypress can attach your component to the DOM.`);
};

export const mountHook = gone('mount_hook');
export const unmount = gone('unmount');

export const mounting = (createRoot) => {
  let shown = null;
  let count = 0;
  const clear = () => {
    shown?.unmount();
    shown = null;
  };
  // A test that a hook ended tells nothing behind it.
  Cypress.on('test:before:run', () => Cypress.everytest.isCarrying || clear());
  Cypress.on('test:after:run', clear);

  const ours = {
    render: (element, root) => {
      shown ??= createRoot(root);
      shown.render(element);
    },
  };

  const nameOf = (type) => (typeof type === 'string' ? type : type?.displayName || type?.name) || 'Unknown';

  const show = (element, options, key, { own = ours, isNew } = {}) =>
    cy.then({ log: false }, Cypress.everytest.mounts(() => {
      if (isNew) clear();
      own.render(createElement(options.strict ? StrictMode : Fragment, { key }, element), getContainerEl(), options.ReactDom ?? own.reactDom);
      if (options.log !== false) Cypress.log({ name: 'mount', message: [`<${nameOf(element?.type)} ... />`] });
      return new Cypress.Promise((resolve) => setTimeout(resolve)).then(() => ({ component: element, rerender: (other) => show(other, options, key, { own }), ...(isOld && { unmount }) }));
    }, element, options));

  const mount = (element, options = {}) => {
    if (isOld && options.alias) Cypress.utils.throwErrByPath('mount.alias', options.alias);
    refuseStyles(options);
    return show(element, options, `everytest-${count++}`, { isNew: true });
  };
  /** `mount` for who brings a `render` of their own. */
  const makeMountFn = (_kind, element, options = {}, key = `everytest-${count++}`, own = {}) => {
    if (!own.render || !own.reactDom) throw new Error('internalMountOptions must be provided with `render` and `reactDom` parameters');
    return show(element, options, key, { own });
  };
  // It cannot be given a `render`, so Cypress fails here each time.
  const createMount = (defaults) => (element, options) => makeMountFn('mount', element, { ...defaults, ...options });
  const makeUnmountFn = () => cy.then({ log: false }, Cypress.everytest.mounts(() => clear()));
  return { createMount, makeMountFn, makeUnmountFn, mount };
};
