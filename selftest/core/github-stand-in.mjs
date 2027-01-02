// As much of GitHub's API as the plugin needs, for one repository. What it was asked and what came of it is in a file.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';

const [, , folder, file, token] = process.argv;
const state = { asked: [], refs: {}, pulls: [], commits: {}, trees: {}, blobs: {}, limits: 0, drafts: true, hides: [], ...JSON.parse(readFileSync(file, 'utf8')) };
const save = () => writeFileSync(file, JSON.stringify(state));
const git = (...words) => execFileSync('git', ['-C', folder, ...words], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
const fail = (status, message, headers = {}) => { throw Object.assign(new Error(message), { status, headers }); };
const put = (things, letter, thing) => {
  const sha = letter.repeat(39) + (Object.keys(things).length + 1);
  things[sha] = thing;
  return { sha };
};

function commit(sha) {
  if (state.commits[sha]) return { sha, ...state.commits[sha] };
  if (state.hides.includes(sha)) fail(404, 'Not Found');
  try {
    return { sha, message: git('log', '-1', '--format=%B', sha), tree: { sha: git('rev-parse', `${sha}^{tree}`) } };
  } catch { fail(404, 'Not Found'); }
}

const routes = {
  'GET branches': () => [],
  'GET git/commits/(.+)': (_, sha) => commit(sha),
  'GET git/ref/heads/(.+)': (_, name) => state.refs[name] ? { object: { sha: state.refs[name] } } : fail(404, 'Not Found'),
  'GET git/matching-refs/heads/(.+)': (_, start) => Object.keys(state.refs).filter(name => name.startsWith(start)).map(name => ({ ref: `refs/heads/${name}` })),
  'GET pulls': ({ query }) => state.pulls.filter(pull => `acme:${pull.head}` === query.get('head')),
  'POST git/blobs': ({ body }) => put(state.blobs, 'b', Buffer.from(body.content, body.encoding).toString()),
  'POST git/trees': ({ body }) => put(state.trees, 'c', body),
  'POST git/commits': ({ body }) => put(state.commits, 'd', { ...body, tree: { sha: body.tree } }),
  'POST git/refs': ({ body }) => { state.refs[body.ref.replace('refs/heads/', '')] = body.sha; return {}; },
  'PATCH git/refs/heads/(.+)': ({ body }, name) => { state.refs[name] = body.sha; return {}; },
  'DELETE git/refs/heads/(.+)': (_, name) => { delete state.refs[name]; },
  'POST pulls'({ body }) {
    if (!state.drafts) fail(422, 'Draft pull requests are not supported in this repository.');
    const number = state.pulls.length + 1;
    const pull = { ...body, number, state: 'open', merged_at: null, html_url: `https://github.example/acme/shop/pull/${number}` };
    state.pulls.push(pull);
    return pull;
  },
  'PATCH pulls/(.+)': ({ body }, number) => Object.assign(state.pulls.find(pull => pull.number === Number(number)), body),
};

const server = createServer(async (request, response) => {
  let body = '';
  for await (const piece of request) body += piece;
  const { pathname, searchParams: query } = new URL(request.url, 'http://x');
  const answer = (status, said, headers) => { save(); response.writeHead(status, headers).end(said === undefined ? '' : JSON.stringify(said)); };
  try {
    const path = pathname.replace('/repos/acme/shop/', '');
    state.asked.push(`${request.method} ${path}`);
    if (request.headers.authorization !== `Bearer ${token}`) fail(401, 'Bad credentials');
    if (state.limits-- > 0) fail(403, 'You have exceeded a secondary rate limit', { 'retry-after': '1' });
    for (const [route, act] of Object.entries(routes)) {
      const found = `${request.method} ${decodeURIComponent(path)}`.match(new RegExp(`^${route}$`));
      if (found) return answer(200, act({ query, body: body && JSON.parse(body) }, ...found.slice(1)));
    }
    fail(404, 'Not Found');
  } catch (error) {
    answer(error.status ?? 500, { message: error.message }, error.headers);
  }
});
server.listen(0, '127.0.0.1', () => console.log(server.address().port));
