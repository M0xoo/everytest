// Stands in for a service that people sign in with, as OAuth 2 has it. The header `x-person` says who sits at the browser.
// `/came?person=…&at=…` says when somebody came to the service, which is long ago otherwise. Without `at` it does not tell.
// It also gives CI jobs their tokens, as GitHub does: what the address of a job has after `/job?` is what its token says.
import { createHash, createSign, generateKeyPairSync, randomUUID } from 'node:crypto';
import { createServer } from 'node:http';

const codes = new Map();
const tokens = new Map();
const came = new Map();
const [ours, theirs] = [1, 2].map(() => generateKeyPairSync('rsa', { modulusLength: 2048 }));

const encoded = value => Buffer.from(JSON.stringify(value)).toString('base64url');

function tokenOf({ signedBy, alg = 'RS256', ...claims }) {
  const now = Math.floor(Date.now() / 1000);
  const said = `${encoded({ alg, kid: 'one', typ: 'JWT' })}.${encoded({ iss: address(), nbf: now, exp: now + 300, ...claims })}`;
  if (alg === 'none') return `${said}.`;
  return `${said}.${createSign('RSA-SHA256').update(said).sign((signedBy === 'others' ? theirs : ours).privateKey, 'base64url')}`;
}

const server = createServer(async (request, response) => {
  const url = new URL(request.url, 'http://localhost');
  const answer = (status, value) => {
    response.writeHead(status, { 'content-type': 'application/json' });
    response.end(JSON.stringify(value));
  };
  if (url.pathname === '/authorize') {
    const back = new URL(url.searchParams.get('redirect_uri'));
    back.searchParams.set('state', url.searchParams.get('state'));
    const person = request.headers['x-person'];
    if (person) {
      const code = randomUUID();
      codes.set(code, { person, back: url.searchParams.get('redirect_uri'), challenge: url.searchParams.get('code_challenge') });
      back.searchParams.set('code', code);
    } else {
      back.searchParams.set('error', 'access_denied');
      back.searchParams.set('error_description', 'Nobody agreed to this');
    }
    response.writeHead(302, { location: back.href }).end();
  } else if (url.pathname === '/token' && request.method === 'POST') {
    let body = '';
    for await (const part of request) body += part;
    const form = new URLSearchParams(body);
    const code = codes.get(form.get('code'));
    codes.delete(form.get('code'));
    const isClient = form.get('client_id') === 'everytest' && form.get('client_secret') === process.env.STAND_IN_SECRET;
    if (!isClient) return answer(401, { error: 'invalid_client' });
    const isRight =
      code &&
      form.get('redirect_uri') === code.back &&
      createHash('sha256').update(form.get('code_verifier')).digest('base64url') === code.challenge;
    if (!isRight) return answer(400, { error: 'invalid_grant' });
    const token = randomUUID();
    tokens.set(token, code.person);
    answer(200, { access_token: token, token_type: 'bearer' });
  } else if (url.pathname === '/.well-known/openid-configuration') {
    answer(200, { issuer: address(), jwks_uri: `${address()}/keys` });
  } else if (url.pathname === '/keys') {
    answer(200, { keys: [{ ...ours.publicKey.export({ format: 'jwk' }), kid: 'one', alg: 'RS256', use: 'sig' }] });
  } else if (url.pathname === '/job') {
    if (request.headers.authorization !== 'Bearer of-this-job') return answer(401, { message: 'whose job?' });
    const { audience, exp, ...claims } = Object.fromEntries(url.searchParams);
    answer(200, { value: tokenOf({ aud: audience, ...claims, ...(exp ? { exp: Number(exp) } : {}) }) });
  } else if (url.pathname === '/came') {
    came.set(url.searchParams.get('person'), url.searchParams.get('at'));
    answer(200, {});
  } else if (url.pathname === '/person') {
    const person = tokens.get(request.headers.authorization?.replace('Bearer ', ''));
    if (!person) return answer(401, { message: 'who?' });
    answer(200, { id: createHash('sha256').update(person).digest().readUInt32BE(), login: person, created_at: came.has(person) ? came.get(person) : '2020-02-29T12:00:00Z' });
  } else {
    answer(404, { message: 'there is no such page' });
  }
});
const address = () => `http://127.0.0.1:${server.address().port}`;
server.listen(0, '127.0.0.1', () => console.log(`listening on ${address()}`));
