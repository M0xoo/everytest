// The runtime as one script: its files share one scope, and what they stand on stays out of the page's way.
import { readFileSync } from 'node:fs';

const read = (name) => readFileSync(new URL(name, import.meta.url), 'utf8');
const LIBRARIES = ['jquery', 'lodash', 'chai', 'sinon', 'bluebird', 'minimatch', 'buffer'];
const PARTS = ['errors', 'events', 'core', 'page', 'elements', 'queries', 'accessible', 'assertions', 'control', 'matching', 'network', 'node', 'doubles', 'storage', 'actions', 'keyboard', 'tests', 'log', 'cypress', 'modules', 'origin', 'journal', 'component', 'boot'];

const TAKE = `
const taken = {};
for (const name of ['jQuery', '$', '_', 'chai', 'sinon', 'P', 'minimatch', '__everytest_buffer']) {
  taken[name] = window[name];
  delete window[name];
}
const { chai, sinon, minimatch, __everytest_buffer: bufferLibrary, jQuery: $, _: lodash, P: Bluebird } = taken;
window.Promise = window.__everytest_promise;
`;

export const runtime = () =>
  [
    'window.__everytest_promise = window.Promise;',
    ...LIBRARIES.map((name) => read(`vendor/${name}.js`)),
    '(() => {',
    "'use strict';",
    TAKE,
    ...PARTS.map((name) => read(`runtime/${name}.js`)),
    '})();',
  ].join('\n');

/** What the worker has in common with the page: which requests a route is about. */
export const matching = () => `${read('vendor/minimatch.js')}\n(() => { const { minimatch } = window; ${read('runtime/matching.js')}\nwindow.matchesRequest = matchesRequest; })();`;
