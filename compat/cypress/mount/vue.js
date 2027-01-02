// `mount` for Vue 3, as test files import it from `cypress/vue`.
import * as VueTestUtils from '../vendor/vue-test-utils.js';
import { gone, isOld, refuseStyles } from './gone.js';

const ROOT = '[data-cy-root]';

let wrapper = null;
const clear = () => {
  wrapper?.unmount();
  wrapper = null;
  document.querySelector(ROOT)?.replaceChildren();
};
// A test that a hook ended tells nothing behind it.
Cypress.on('test:before:run', () => Cypress.everytest.isCarrying || clear());
Cypress.on('test:after:run', clear);

const nameOf = ({ name, __name, __file } = {}) => name || __name || __file?.split('/').at(-1).replace(/\.\w+$/, '') || 'unknown';

/** What Cypress 13 gives: two parts that do not show, and an error for who takes it for the wrapper that it once was. */
const oldMounted = (parts) =>
  new Proxy(Object.defineProperties({}, { wrapper: { value: parts.wrapper }, component: { value: parts.component } }), {
    get: (own, name) => (Object.hasOwn(own, name) ? own[name] : name in parts.wrapper && !(name in Object.prototype) ? Cypress.utils.throwErrByPath('mount.vue_yielded_value') : undefined),
  });

export const mount = (shown, options = {}) => {
  refuseStyles(options);
  return cy.then({ log: false }, Cypress.everytest.mounts(() => {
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
    const mounted = isOld ? oldMounted({ wrapper, component }) : { wrapper, component };
    return new Cypress.Promise((resolve) => setTimeout(resolve)).then(() => mounted);
  }, shown, options));
};

export const mountCallback = gone('mount_callback');
export { VueTestUtils };
