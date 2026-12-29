// Stands in for a service that people sign in with, as OAuth 2 has it. The header `x-person` says who sits at the browser.
import { createHash, randomUUID } from 'node:crypto';
import { createServer } from 'node:http';

const codes = new Map();
const tokens = new Map();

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
    const isRight =
      code &&
      form.get('client_id') === 'everytest' &&
      form.get('client_secret') === process.env.STAND_IN_SECRET &&
      form.get('redirect_uri') === code.back &&
      createHash('sha256').update(form.get('code_verifier')).digest('base64url') === code.challenge;
    if (!isRight) return answer(400, { error: 'invalid_grant' });
    const token = randomUUID();
    tokens.set(token, code.person);
    answer(200, { access_token: token, token_type: 'bearer' });
  } else if (url.pathname === '/person') {
    const person = tokens.get(request.headers.authorization?.replace('Bearer ', ''));
    if (!person) return answer(401, { message: 'who?' });
    answer(200, { id: createHash('sha256').update(person).digest().readUInt32BE(), login: person });
  } else {
    answer(404, { message: 'there is no such page' });
  }
});
server.listen(0, '127.0.0.1', () => console.log(`listening on http://127.0.0.1:${server.address().port}`));
