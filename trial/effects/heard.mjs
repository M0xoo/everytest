// Compares what a server heard during a test in several rounds of Playwright and in EveryTest.
const isAsset = ({ method, url }) => method === 'GET' && /^\/(_next\/(static|image)|favicon)/.test(url);
const isAhead = ({ headers }) => 'next-router-prefetch' in headers;
/** What a browser fetches by itself, and may not get to before the test ends. */
const isExtra = (request) => isAsset(request) || isAhead(request);
const told = ({ number, isWhole, status, ...request }) => JSON.stringify({ ...request, status: isWhole ? status : 'cut off' });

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
  const extras = (round) => new Set(round.filter(isExtra).map(({ url }) => url.replace(/([?&])_rsc=[^&]*/, '$1_rsc')));
  const anyExtra = new Set(theirs.flatMap((round) => [...extras(round)]));
  return {
    steady: steady.reduce((sum, one) => sum + perRound[0].get(one), 0),
    unsteady: all.size - steady.length,
    isOrdered,
    problems,
    extras: [...extras(mine)].filter((url) => !anyExtra.has(url)).map((url) => `never fetched in Playwright: ${url}`),
  };
}
