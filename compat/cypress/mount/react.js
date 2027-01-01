// `mount` for React, as test files import it from `cypress/react`. How a root is made depends on the version of React.
import { createElement, Fragment, StrictMode } from 'react';

const ROOT = '[data-cy-root]';

export const getContainerEl = () => {
  const found = document.querySelector(ROOT);
  if (found) return found;
  throw new Error(`No element found that matches selector ${ROOT}. Please add a root element with data-cy-root attribute to your "component-index.html" file so that Cypress can attach your component to the DOM.`);
};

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

  const nameOf = (type) => (typeof type === 'string' ? type : type?.displayName || type?.name) || 'Unknown';

  const show = (element, options, key) =>
    cy.then({ log: false }, () => {
      shown ??= createRoot(getContainerEl());
      shown.render(createElement(options.strict ? StrictMode : Fragment, { key }, element));
      if (options.log !== false) Cypress.log({ name: 'mount', message: [`<${nameOf(element?.type)} ... />`] });
      return new Cypress.Promise((resolve) => setTimeout(resolve)).then(() => ({ component: element, rerender: (other) => show(other, options, key), ...(Number.parseInt(Cypress.version, 10) < 14 && { unmount }) }));
    });

  const mount = (element, options = {}) => {
    cy.then({ log: false }, clear);
    return show(element, options, `everytest-${count++}`);
  };

  const unmount = () => cy.then({ log: false }, clear);
  const makeMountFn = (_kind, element, options) => mount(element, options);
  const createMount = (defaults) => (element, options) => mount(element, { ...defaults, ...options });
  const makeUnmountFn = () => unmount();
  /** Shows what calls a hook, and gives what the hook gave last. */
  const mountHook = (hook) => {
    const result = { current: undefined, error: null };
    const Caller = () => {
      try {
        result.current = hook();
        result.error = null;
      } catch (error) {
        result.error = error;
      }
      return null;
    };
    return mount(createElement(Caller)).then(() => result);
  };
  return { createMount, makeMountFn, makeUnmountFn, mount, mountHook, unmount };
};
