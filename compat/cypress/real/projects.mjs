// The real projects whose tests run in both tools. Each has its app, or the server of its app, behind `between.mjs`.

/**
 * `faults`: what the server does when it is wrong: [does it concern this request?, status, answer], or a script for the pages.
 * `begins`: the request with which a test begins; the ones after it belong to that test.
 * `slow`: what takes longer when the server is slower.
 */
export default {
  /** People who pay each other, with a server and a database of its own. */
  payments: {
    folders: ['cypress/tests/api/', 'cypress/tests/ui/'],
    port: 3001,
    server: 3011,
    page: 'build/index.html',
    support: 'cypress/support/e2e.ts',
    begins: '/testData/seed',
    slow: (method, url) => url === '/testData/seed',
    faults: [
      [(method, url) => method === 'POST' && url.startsWith('/likes/'), 500, '{}'],
      [(method, url) => method === 'POST' && url.startsWith('/comments/'), 200, '{}'],
      [(method, url) => method === 'GET' && url.startsWith('/notifications'), 200, '{"results":[]}'],
      [(method, url, body) => method === 'POST' && url.startsWith('/graphql') && /deleteBankAccount/i.test(body), 200, '{"data":{"deleteBankAccount":true}}'],
    ],
  },
  /** An editor for queries, with one page and a server that answers them. */
  editor: {
    folders: ['cypress/e2e/'],
    port: 8080,
    server: 8081,
    support: 'cypress/support/e2e.ts',
    slow: (method, url) => method === 'GET' && /^\/(\?|$)/.test(url),
    faults: [[(method, url, body) => method === 'POST' && url.startsWith('/graphql') && !body.includes('IntrospectionQuery'), 200, '{"data":{"wrong":true}}']],
  },
  /** The parts of which others build their pages, each on a page of its own. Nothing is sent to a server. */
  parts: {
    folders: ['cypress/integration/'],
    port: 3000,
    server: 3010,
    support: 'cypress/support/index.js',
    slow: (method, url) => method === 'GET' && /-nav-link(\?|$)/.test(url),
    // Boxes that cannot be ticked.
    wrongPage: `addEventListener('click', (event) => { if (event.target.matches?.('input[type=checkbox], input[type=radio]')) { event.preventDefault(); event.stopImmediatePropagation(); } }, true);`,
  },
};
