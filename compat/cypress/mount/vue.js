// `mount` for Vue 3, as test files import it from `cypress/vue`.
import * as VueTestUtils from '../vendor/vue-test-utils.js';

const ROOT = '[data-cy-root]';

const isOld = Number.parseInt(Cypress.version, 10) < 14;
let wrapper = null;
const clear = () => {
  wrapper?.unmount();
  wrapper = null;
  document.querySelector(ROOT)?.replaceChildren();
};
// A test that a hook ended tells nothing behind it.
Cypress.on('test:before:run', clear);
Cypress.on('test:after:run', clear);

const nameOf = ({ name, __name, __file } = {}) => name || __name || __file?.split('/').at(-1).replace(/\.\w+$/, '') || 'unknown';

export const mount = (shown, options = {}) =>
  cy.then({ log: false }, () => {
    clear();
    const root = document.querySelector(ROOT);
    if (!root) throw new Error(`No element found that matches selector ${ROOT}. Please add a root element with data-cy-root attribute to your "component-index.html" file so that Cypress can attach your component to the DOM.`);
    const place = Object.assign(document.createElement('div'), { id: '__cy_vue_root' });
    root.append(place);
    const { log, ...others } = options;
    wrapper = VueTestUtils.mount(shown, { ...others, attachTo: place });
    Cypress.vueWrapper = wrapper;
    Cypress.vue = wrapper.vm;
    if (log !== false) Cypress.log({ name: 'mount', message: [`<${nameOf(shown)} ... />`] });
    const component = wrapper.vm;
    // Cypress 13 still gives the wrapper itself, with these two in it.
    const mounted = isOld ? Object.defineProperties(Object.create(wrapper), { wrapper: { value: wrapper }, component: { value: component } }) : { wrapper, component };
    return new Cypress.Promise((resolve) => setTimeout(resolve)).then(() => mounted);
  });

export const mountCallback = (component, options) => () => mount(component, options);
export { VueTestUtils };
