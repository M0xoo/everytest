// The file that tells programs what the key of a project opens, against what the server answers.
import { type Somebody, enter, expect, test } from './team';

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const named = (id: string) => ({ id, project: '', file: 'a.spec.ts', line: 3, titles: ['shop', id], plugins: [] });
const began = (id: string) => ({ event: 'began', test: id, attempt: 0, carries_on: false, at: 0, worker: 0 });
const PICTURE = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');

/** What of an answer is not as its schema says. */
function wrong(api: any, schema: any, value: any, at = 'answer'): string[] {
  if (schema.$ref) return wrong(api, schema.$ref.slice(2).split('/').reduce((place: any, part: string) => place[part], api), value, at);
  const choices = schema.anyOf ?? schema.oneOf;
  if (choices) return choices.some((choice: any) => wrong(api, choice, value, at).length === 0) ? [] : [`${at} is none of its choices`];
  if (schema.const !== undefined) return schema.const === value ? [] : [`${at} is not ${schema.const}`];
  if (schema.enum && !schema.enum.includes(value)) return [`${at} is ${value}, which is not in ${schema.enum}`];
  const kind = value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value;
  const kinds = [schema.type].flat().map(type => (type === 'integer' ? 'number' : type));
  if (!kinds.includes(kind)) return [`${at} is ${kind} and not ${kinds}`];
  if (kind === 'array') return value.flatMap((item: any, index: number) => wrong(api, schema.items, item, `${at}[${index}]`));
  if (kind !== 'object') return [];
  const missing = (schema.required ?? []).filter((name: string) => !(name in value)).map((name: string) => `${at}.${name} is missing`);
  return Object.entries(value).reduce(
    (all, [name, field]) => [...all, ...(schema.properties[name] ? wrong(api, schema.properties[name], field, `${at}.${name}`) : [`${at}.${name} is not in the file`])],
    missing,
  );
}

async function keyFor(rosa: Somebody, reads: boolean): Promise<string> {
  return (await rosa.ask('POST', `/accounts/${rosa.account}/keys`, { name: 'CI', project: 'shop', reads })).body.key;
}

test('the file says what each address answers', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-openapi');
  await rosa.ask('POST', `/accounts/${rosa.account}/projects`, { id: 'shop' });
  const [key, reader] = [await keyFor(rosa, false), await keyFor(rosa, true)];
  const send = async (method: string, path: string, body: string | Buffer) =>
    (await fetch(`${server.address}/v1${path}`, { method, headers: { authorization: `Bearer ${key}` }, body })).json() as any;
  const begin = async (id: string) => (await send('POST', '/runs', JSON.stringify({ id, branch: 'main', commit: 'c1', message: 'Say it' }))).id;
  const run = await begin('first');
  await send('PUT', `/runs/${run}/pictures/1.png`, PICTURE);
  await send('POST', `/runs/${run}/events?from=0`, lines(
    { event: 'found', tests: [named('pays'), named('asks')] },
    began('pays'), { event: 'ended', test: 'pays', status: 'failed', duration: 5, kept: false, errors: [{ message: 'no button' }], page_errors: [] },
    began('asks'), { event: 'ended', test: 'asks', status: 'passed', duration: 5, kept: false, errors: [], page_errors: [] },
    { event: 'finished', passed: false, duration: 9 },
  ));
  const second = await begin('second');

  const file = await fetch(`${server.address}/v1/openapi.json`);
  expect([file.status, file.headers.get('content-type')]).toEqual([200, 'application/json']);
  const api = await file.json() as any;
  const given: Record<string, string> = { account: rosa.account, run, picture: '1.png' };
  const ask = (path: string, method: string, token: string, names = given) =>
    fetch(server.address + path.replace(/\{(\w+)\}/g, (_, name) => names[name]), { method, headers: { authorization: `Bearer ${token}` } });

  for (const [path, methods] of Object.entries<any>(api.paths)) {
    for (const [method, { responses }] of Object.entries<any>(methods)) {
      const stops = method === 'post';
      const answer = await ask(path, method.toUpperCase(), stops ? key : reader, stops ? { ...given, run: second } : given);
      expect(answer.status, path).toBe(200);
      const kind = answer.headers.get('content-type')!.split(';')[0];
      expect(Object.keys(responses[200].content), path).toContain(kind);
      for (const name of Object.keys(responses[200].headers ?? {})) expect(answer.headers.get(name), `${name} of ${path}`).toMatch(/^\d+$/);
      if (kind === 'application/json') expect(wrong(api, responses[200].content[kind].schema, await answer.json()), path).toEqual([]);

      const refused = await ask(path, method.toUpperCase(), 'everytest_key_wrong');
      expect(refused.status, path).toBe(401);
      expect(wrong(api, api.components.responses.Refused.content['application/json'].schema, await refused.json()), path).toEqual([]);
    }
  }
});
