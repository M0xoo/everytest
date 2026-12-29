// Which requests `cy.intercept` is about. The worker uses this file too, to let all others pass.

const matchesText = (pattern, text) => {
  if (pattern && typeof pattern === 'object') return new RegExp(pattern.source, pattern.flags).test(text);
  return text === pattern || minimatch(text, pattern, { matchBase: true });
};

/** An address is meant as a whole, or from its path on. */
const matchesUrl = (pattern, url) => {
  const { origin, pathname, search } = url;
  const texts = [url.href, `${pathname}${search}`];
  if (!search && pathname === '/') texts.push(origin);
  if (pattern && typeof pattern === 'object') return matchesText(pattern, url.href);
  if (texts.some((text) => matchesText(pattern, text))) return true;
  // Without a slash in front it is meant from the start all the same.
  return !/^([a-z]+:\/\/|[/*])/i.test(pattern) && matchesText(`/${pattern}`, texts[1]);
};

const matchesRequest = (matcher, { url: address, method, headers, resourceType }) => {
  const url = new URL(address);
  const about = {
    method: () => matcher.method === '*' || matchesText(typeof matcher.method === 'string' ? matcher.method.toUpperCase() : matcher.method, method),
    url: () => matchesUrl(matcher.url, url),
    path: () => matchesText(matcher.path, `${url.pathname}${url.search}`),
    pathname: () => matchesText(matcher.pathname, url.pathname),
    hostname: () => matchesText(matcher.hostname, url.hostname),
    port: () => [matcher.port].flat().map(String).includes(url.port || (url.protocol === 'https:' ? '443' : '80')),
    https: () => matcher.https === (url.protocol === 'https:'),
    resourceType: () => matchesText(matcher.resourceType, resourceType),
    query: () => Object.entries(matcher.query).every(([name, pattern]) => url.searchParams.has(name) && matchesText(pattern, url.searchParams.get(name))),
    headers: () => Object.entries(matcher.headers).every(([name, pattern]) => name.toLowerCase() in headers && matchesText(pattern, headers[name.toLowerCase()])),
    auth: () => {
      const [, coded = ''] = /^Basic (.*)$/i.exec(headers.authorization ?? '') ?? [];
      const [username, ...rest] = atob(coded).split(':');
      return Object.entries(matcher.auth).every(([name, pattern]) => matchesText(pattern, { username, password: rest.join(':') }[name] ?? ''));
    },
  };
  return Object.keys(about).every((name) => matcher[name] === undefined || about[name]());
};
