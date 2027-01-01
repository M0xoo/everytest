// `mount` for React, as test files import it from `cypress/react`. How a root is made depends on the version of React.
import { createElement, Fragment, StrictMode } from 'react';

const ROOT = '[data-cy-root]';

export const getContainerEl = () => {
  const found = document.querySelector(ROOT);
  if (found) return found;
  throw new Error(`No element found that matches selector ${ROOT}. Please add a root element with data-cy-root attribute to your "component-index.html" file so that Cypress can attach your component to the DOM.`);
};

/** What Cypress 13 still exports, only to say that it is gone. */
const gone = (name) => () => {
  throw Object.assign(new Error(`\`${name}\` is no longer supported.\n\nhttps://on.cypress.io/migration-11-0-0-component-testing-updates`), { name: 'CypressError' });
};
export const mountHook = gone('mountHook');
export const unmount = gone('unmount');

export const mounting = (createRoot) => {
  let shown = null;
  let count = 0;
  const clear = () => {
    shown?.unmount();
    shown = null;
  };
  // A test that a hook ended tells nothing behind it.
  Cypress.on('test:before:run', clear);
  Cypress.on('test:after:run', clear);

  const ours = {
    render: (element, root) => {
      shown ??= createRoot(root);
      shown.render(element);
    },
    cleanup: clear,
  };

  const nameOf = (type) => (typeof type === 'string' ? type : type?.displayName || type?.name) || 'Unknown';

  const show = (element, options, key, isNew, own = ours) =>
    cy.then({ log: false }, () => {
      if (isNew) own.cleanup?.();
      own.render(createElement(options.strict ? StrictMode : Fragment, { key }, element), getContainerEl(), options.ReactDom ?? own.reactDom);
      if (options.log !== false) Cypress.log({ name: 'mount', message: [`<${nameOf(element?.type)} ... />`] });
      return new Cypress.Promise((resolve) => setTimeout(resolve)).then(() => ({ component: element, rerender: (other) => show(other, options, key, false, own), ...(Number.parseInt(Cypress.version, 10) < 14 && { unmount }) }));
    });

  const mount = (element, options = {}) => show(element, options, `everytest-${count++}`, true);
  /** `mount` for who brings a `render` of their own. */
  const makeMountFn = (kind, element, options = {}, key = `everytest-${count++}`, own = {}) => {
    if (!own.render || !own.reactDom) throw new Error('internalMountOptions must be provided with `render` and `reactDom` parameters');
    return show(element, options, key, kind === 'mount', own);
  };
  const createMount = (defaults) => (element, options) => mount(element, { ...defaults, ...options });
  const makeUnmountFn = () => cy.then({ log: false }, clear);
  return { createMount, makeMountFn, makeUnmountFn, mount };
};
