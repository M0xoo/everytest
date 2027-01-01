// Compares what a server heard during a test in several rounds of Playwright and in EveryTest.
const withoutHash = (url) => url.replace(/([?&])_rsc=[^&]*/, '$1_rsc');
const PARTS = ['script', 'style', 'image', 'font', 'worker', 'sharedworker', 'manifest'];
const isAsset = ({ method, url, headers }) => method === 'GET' && (PARTS.includes(headers['sec-fetch-dest']) || /^\/(_next\/(static|image)|favicon|__vite)/.test(url));
const isAhead = ({ headers }) => 'next-router-prefetch' in headers;
/** What a browser fetches by itself, and may not get to before the test ends. */
const isExtra = (request) => isAsset(request) || isAhead(request);
const STATE = 'next-router-state-tree';
/** `_rsc` is made from headers that are compared themselves, and a browser makes up the boundary of a form each time. */
const told = ({ number, at, isWhole, status, ...request }) => {
  const { [STATE]: state, ...headers } = request.headers;
  const [, boundary] = /boundary=(\S+)/.exec(headers['content-type'] ?? '') ?? [];
  const text = JSON.stringify({ ...request, headers, url: withoutHash(request.url), status: isWhole ? status : 'cut off' });
  return boundary ? text.replaceAll(boundary, '<boundary>') : text;
};
const statesOf = (round) => round.filter((request) => !isExtra(request) && request.headers[STATE]).map(({ url, headers }) => `${withoutHash(url)} ${decodeURIComponent(headers[STATE])}`);

const counts = (requests) => {
  const found = new Map();
  for (const one of requests) found.set(one, (found.get(one) ?? 0) + 1);
  return found;
};

export function compare(theirs, mine) {
  const rounds = theirs.map((round) => round.filter((request) => !isExtra(request)).map(told));
  const got = mine.filter((request) => !isExtra(request)).map(told);
  const perRound = rounds.map(counts);
  const all = new Set(rounds.flat());
  const steady = [...all].filter((one) => perRound.every((round) => round.get(one) === perRound[0].get(one)));
  const ours = counts(got);
  const problems = [
    ...steady.filter((one) => ours.get(one) !== perRound[0].get(one)).map((one) => `${ours.get(one) ?? 0} times and not ${perRound[0].get(one)}: ${one}`),
    ...[...ours.keys()].filter((one) => !all.has(one)).map((one) => `never in Playwright: ${one}`),
  ];
  const inOrder = (requests) => requests.filter((one) => steady.includes(one)).join('\n');
  const isOrdered = rounds.every((round) => inOrder(round) === inOrder(rounds[0]));
  if (!problems.length && isOrdered && inOrder(got) !== inOrder(rounds[0])) problems.push('the same requests in another order');
  const extras = (round) => new Set(round.filter(isExtra).map(({ url }) => withoutHash(url)));
  const everyExtra = [...extras(theirs[0])].filter((url) => theirs.every((round) => extras(round).has(url)));
  const fetched = extras(mine);
  const theirStates = new Set(theirs.flatMap(statesOf));
  const end = Math.max(...mine.filter((request) => !isExtra(request)).map(({ at }) => at));
  const anyExtra = new Set(theirs.flatMap((round) => [...extras(round)]));
  return {
    steady: steady.reduce((sum, one) => sum + perRound[0].get(one), 0),
    unsteady: all.size - steady.length,
    isOrdered,
    problems,
    states: statesOf(mine).filter((state) => !theirStates.has(state)).map((state) => `${state}\n    and in Playwright ${[...theirStates].join(' | ')}`),
    extras: [
      ...mine.filter((request) => isExtra(request) && !anyExtra.has(withoutHash(request.url))).map(({ url, at }) => `never fetched in Playwright: ${withoutHash(url)}, ${at - end} ms after the last other request`),
      ...everyExtra.filter((url) => !fetched.has(url)).map((url) => `always fetched in Playwright: ${url}`),
    ],
  };
}
