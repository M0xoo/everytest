// Cookies, storage and sessions.

const cookieUrl = () => (page.hasVisited && !page.elsewhere ? page.window.location.href : baseOf() ?? location.href);
const cookieName = (command, name) => {
  if (typeof name !== 'string') stop(`\`cy.${command}()\` must be passed a string argument for \`name\`.`);
};
const cookieTime = (options) => options?.timeout ?? setting('responseTimeout');
const askingFor = (options) => (isVersion(16) ? options?.timeout ?? setting('defaultCommandTimeout') : setting('defaultCommandTimeout'));

parent('getCookie', async function (name, options) {
  cookieName('getCookie', name);
  this.limit = Infinity;
  await refetch(this, async () => (await call('cookies', { url: cookieUrl(), domain: options?.domain })).find((one) => one.name === name) ?? null, askingFor(options));
});
parent('getCookies', async function (options) {
  this.limit = Infinity;
  await refetch(this, () => call('cookies', { url: cookieUrl(), domain: options?.domain }), askingFor(options));
});
parent('getAllCookies', async function (options) {
  this.limit = Infinity;
  await refetch(this, () => call('cookies', {}), askingFor(options));
});
parent('setCookie', async function (name, value, options = {}) {
  this.set('timeout', cookieTime(options));
  if (typeof name !== 'string' || typeof value !== 'string') stop('`cy.setCookie()` must be passed two string arguments for `name` and `value`.');
  const { domain, path = '/', secure = false, httpOnly = false, expiry = Math.floor(Date.now() / 1000) + 20 * 365 * 24 * 3600, sameSite } = options;
  if (sameSite !== undefined && !['no_restriction', 'none', 'lax', 'strict', 'unspecified'].includes(String(sameSite).toLowerCase())) stop(`If a \`sameSite\` value is supplied to \`cy.setCookie()\`, it must be a string from the following list:\n  > no_restriction, lax, strict\n\nYou passed:\n  > ${sameSite}`);
  await call('setCookies', { cookies: [{ name, value, path, secure, httpOnly, expiry, sameSite, domain, url: cookieUrl() }] });
  const made = (await call('cookies', { url: cookieUrl(), domain })).find((one) => one.name === name && one.path === path);
  this.keeps = made ?? null;
});
parent('clearCookie', async function (name, options) {
  cookieName('clearCookie', name);
  this.set('timeout', cookieTime(options));
  await call('clearCookies', { name, url: cookieUrl(), domain: options?.domain });
  this.keeps = null;
});
parent('clearCookies', async function (options) {
  this.set('timeout', cookieTime(options));
  await call('clearCookies', { url: cookieUrl(), domain: options?.domain });
  this.keeps = null;
});
parent('clearAllCookies', async function (options) {
  this.set('timeout', cookieTime(options));
  await call('clearCookies', {});
  this.keeps = null;
});

parent('clearLocalStorage', function (keys) {
  if (keys && typeof keys === 'object' && !isRegExp(keys)) keys = undefined;
  for (const name of Object.keys(localStorage)) if (!keys || (isRegExp(keys) ? new RegExp(keys.source, keys.flags).test(name) : name === keys)) localStorage.removeItem(name);
  this.keeps = page.window.localStorage ?? localStorage;
});
for (const [kind, store] of [['Local', localStorage], ['Session', sessionStorage]]) {
  const name = kind.toLowerCase();
  parent(`getAll${kind}Storage`, async function () {
    const others = Object.entries(await elsewhereStored()).filter(([, stored]) => Object.keys(stored[name]).length);
    this.keeps = { ...(store.length && { [location.origin]: { ...store } }), ...Object.fromEntries(others.map(([origin, stored]) => [origin, stored[name]])) };
  });
  parent(`clearAll${kind}Storage`, async function () {
    store.clear();
    await elsewhereStored({ clear: name });
    this.keeps = null;
  });
}

// --- sessions ---

const sessions = new Map();
const keyed = (id) => (typeof id === 'string' ? id : JSON.stringify(id, (_, value) => (value && typeof value === 'object' && !Array.isArray(value) ? Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1))) : value)));
const emptied = async () => {
  page.renew();
  localStorage.clear();
  sessionStorage.clear();
  await elsewhereStored({ clear: true });
  await call('clearCookies', {});
};
const kept = async () => ({ cookies: await call('cookies', {}), local: { ...localStorage }, session: { ...sessionStorage }, others: await elsewhereStored() });

action('session', async function (_, id, setup, options = {}) {
  this.limit = Infinity;
  if (!id || !['string', 'object'].includes(typeof id)) stop('`cy.session()` was passed an invalid argument. The first argument `id` must be an string or serializable object.');
  if (setup !== undefined && typeof setup !== 'function') stop('`cy.session()` was passed an invalid argument. The optional second argument `setup` must be a function.');
  const { validate, cacheAcrossSpecs = false } = options;
  const key = keyed(id);
  const isIsolated = (settingsOf(state.test).testIsolation ?? config.values.testIsolation) !== false;
  if (!sessions.has(key) && cacheAcrossSpecs) {
    const saved = await call('sharedSession', { key });
    if (saved) sessions.set(key, saved);
  }
  /** Answers why the session is no good, if so. */
  const check = async () => {
    if (!validate) return null;
    let verdict;
    try {
      verdict = await runNested(this, () => {
        const result = validate.call(state.context);
        // Only what is promised counts, as in Cypress.
        return isPromise(result) ? result : undefined;
      });
      const last = this.nested.at(-1);
      if (verdict === undefined && last) verdict = subjectOf(chainOf(last.chain)) === false ? false : undefined;
    } catch (error) {
      return error;
    }
    return verdict === false ? new CypressError('Your `cy.session()` **validate** callback returned false.') : null;
  };
  const make = async () => {
    if (!setup) stop(`No session is defined with the name\n\n  **${key}**\n\nIn order to use \`cy.session()\`, provide a \`setup\` as the second argument:\n\n\`cy.session(id, setup)\``);
    if (isIsolated) await emptied();
    else await call('clearCookies', {});
    await runNested(this, () => {
      setup.call(state.context);
    });
    sessions.set(key, await kept());
    const problem = await check();
    if (problem) {
      sessions.delete(key);
      throw reworded(toError(problem), `${toError(problem).message}\n\nThis error occurred while validating the created session. Because validation failed immediately after creating the session, we failed the test.`);
    }
    sessions.set(key, await kept());
    if (cacheAcrossSpecs) await call('sharedSession', { key, session: sessions.get(key) });
  };
  if (sessions.has(key)) {
    await emptied();
    const { cookies, local, session, others } = sessions.get(key);
    Object.assign(localStorage, local);
    Object.assign(sessionStorage, session);
    if (others) await elsewhereStored({ write: others });
    await call('setCookies', { cookies });
    if (await check()) await make();
  } else await make();
  if (isIsolated) page.renew();
  this.keeps = null;
}, { subject: 'optional' });
