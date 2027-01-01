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
  pageInLog.clears();
  page.renew();
  localStorage.clear();
  sessionStorage.clear();
  await elsewhereStored({ clear: true });
  await call('clearCookies', {});
  logCleared();
};
const logCleared = () => isLogHeard() && logEvent('sessions_manager', '', {
  displayName: 'Clear cookies, localStorage and sessionStorage', type: 'system', state: 'passed', ended: true,
  consoleProps: () => ({ Event: 'Cypress.session.clearCurrentSessionData()', Details: 'Clearing the cookies, localStorage and sessionStorage across all domains. This ensures the session is created in clean browser context.' }),
});
const kept = async () => ({ cookies: await call('cookies', {}), local: { ...localStorage }, session: { ...sessionStorage }, others: await elsewhereStored() });

/** What a session holds, as the log lists it. */
const heldBy = ({ cookies, local, session }) => {
  const listed = (name, items, isPlain) => (Object.keys(items).length ? [{ name: `${name} - (${Object.keys(items).length})`, expand: true, ...(isPlain && { label: true }), items }] : []);
  const groups = [...listed('🍪 Cookies', cookies), ...listed('📁 Local Storage', local, true), ...listed('📁 Session Storage', session, true)];
  return groups.length ? { groups: [{ name: `${location.hostname} data:`, expand: true, label: false, groups }] } : {};
};
/** Tells a part of `cy.session` as an entry of its own, with what happens in it below. */
const sessionStep = async (command, title, work, isGroup = true) => {
  if (!command.sessionInLog) return (await work())?.problem;
  let more = {};
  let props = { Step: title };
  const log = logged({ name: 'session', displayName: title === 'Validate Session' ? 'Validate session' : title, message: '', type: 'system', instrument: 'command', ...(isGroup && { groupStart: true }), consoleProps: () => props, more: () => more });
  if (isGroup) groups.push(log);
  try {
    const { held, message, problem, isLast } = (await work()) ?? {};
    if (held) {
      more = heldBy(held);
      props = { id: command.sessionKey, Domains: `This session captured data from ${location.hostname}.`, Step: title, ...(message && { Message: message }) };
    }
    if (problem && !isLast) {
      props = { Error: problem };
      log.error(problem);
    }
    else if (!problem || isVersion(16)) log.end();
    return problem;
  } finally {
    endGroup(log);
  }
};

action('session', async function (_, id, setup, options = {}) {
  this.limit = Infinity;
  if (!id || !['string', 'object'].includes(typeof id)) stop('`cy.session()` was passed an invalid argument. The first argument `id` must be an string or serializable object.');
  if (setup !== undefined && typeof setup !== 'function') stop('`cy.session()` was passed an invalid argument. The optional second argument `setup` must be a function.');
  for (const [name, wanted] of [['validate', 'function'], ['cacheAcrossSpecs', 'boolean']]) {
    if (name in options && typeof options[name] !== wanted) stop(`\`cy.session()\` was passed an invalid option value. **${name}** must be of type **${wanted}** but was **${options[name]}**.`);
  }
  const { validate, cacheAcrossSpecs = false } = options;
  const key = keyed(id);
  this.sessionKey = key;
  const isIsolated = (settingsOf(state.test).testIsolation ?? config.values.testIsolation) !== false;
  if (!sessions.has(key) && cacheAcrossSpecs) {
    const saved = await call('sharedSession', { key });
    if (saved) sessions.set(key, saved);
  }
  /** Answers why the session is no good, if so. */
  const check = (isNew) => validate ? sessionStep(this, 'Validate Session', async () => {
    const problem = await verdictOf();
    if (problem && isNew) return { problem, isLast: true };
    return problem ? { problem: reworded(problem, `${problem.message}\n\nThis error occurred while validating the restored session. Because validation failed, we will try to recreate the session.`) } : { held: sessions.get(key), message: 'The following is the collected session data after the session was successfully validated:' };
  }) : null;
  const verdictOf = async () => {
    let verdict;
    let isPromised = false;
    try {
      verdict = await runNested(this, () => {
        const result = validate.call(state.context);
        // Only what is promised counts, as in Cypress.
        isPromised = isPromise(result);
        return isPromised ? result : undefined;
      });
      const last = this.nested.at(-1);
      if (verdict === undefined && last) verdict = subjectOf(chainOf(last.chain)) === false ? false : undefined;
    } catch (error) {
      return error;
    }
    return verdict === false ? new CypressError(isPromised ? 'Your `cy.session` **validate** promise resolved false.' : 'Your `cy.session()` **validate** callback returned false.') : null;
  };
  const hold = () => tellLater(this, { session: { id: key, Domains: `This session captured data from ${location.hostname}.` }, held: heldBy(sessions.get(key)) });
  const status = (name) => this.sessionInLog?.set({ sessionInfo: { id: key, isGlobalSession: cacheAcrossSpecs, status: name } });
  const make = async (isAgain = false) => {
    if (!setup) stop(`No session is defined with the name\n\n  **${key}**\n\nIn order to use \`cy.session()\`, provide a \`setup\` as the second argument:\n\n\`cy.session(id, setup)\``);
    status(isAgain ? 'recreating' : 'creating');
    if (isIsolated) await emptied();
    else {
      await call('clearCookies', {});
      logCleared();
    }
    await sessionStep(this, isAgain ? 'Recreate session' : 'Create new session', async () => {
      await runNested(this, () => {
        setup.call(state.context);
      });
      sessions.set(key, await kept());
      hold();
      return { held: sessions.get(key), message: 'The following is the collected session data after the session was successfully setup:' };
    });
    const problem = await check(true);
    if (problem) {
      sessions.delete(key);
      throw reworded(toError(problem), `${toError(problem).message}\n\nThis error occurred while validating the created session. Because validation failed immediately after creating the session, we failed the test.`);
    }
    sessions.set(key, await kept());
    if (cacheAcrossSpecs) await call('sharedSession', { key, session: sessions.get(key) });
  };
  let end = 'created';
  if (sessions.has(key)) {
    status('restoring');
    end = 'restored';
    await emptied();
    await sessionStep(this, 'Restore saved session', async () => {
      const { cookies, local, session, others } = sessions.get(key);
      Object.assign(localStorage, local);
      Object.assign(sessionStorage, session);
      if (others) await elsewhereStored({ write: others });
      await call('setCookies', { cookies });
      hold();
      return { held: sessions.get(key) };
    }, false);
    if (await check(false)) {
      end = 'recreated';
      this.warns = true;
      await make(true);
    }
  } else await make();
  status(end);
  if (isIsolated) {
    pageInLog.clears();
    page.renew();
  }
  this.keeps = null;
}, { subject: 'optional' });
