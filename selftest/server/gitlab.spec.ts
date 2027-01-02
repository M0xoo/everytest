// What a merge request on GitLab shows of its runs: one comment, written by the plugin `gitlab`. GitLab is a stand-in here.
import { randomUUID } from 'node:crypto';
import { type Server as Http, createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { type Server, enter, expect, serve, test as base } from './team';

const ME = 7;

/** The comments of merge request 5 of each project. What it answers is a copy, so ask again for what is there now. */
class GitLab {
  readonly token = randomUUID();
  private readonly projects = new Map<string, any[]>();
  private readonly asked: string[] = [];
  private lost = 0;
  private made = 0;
  private readonly http: Http = createServer(async (request, response) => {
    let body = '';
    for await (const piece of request) body += piece;
    const { pathname, searchParams: query } = new URL(request.url!, 'http://x');
    const say = (status: number, said: object) => void response.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(said));
    if (request.headers['private-token'] !== this.token) return say(401, { message: '401 Unauthorized' });
    if (pathname === '/api/v4/user') return say(200, { id: ME });
    const [, project, id] = pathname.match(/^\/api\/v4\/projects\/(\d+)\/merge_requests\/5\/notes(?:\/(\d+))?$/) ?? [];
    this.asked.push(`${request.method} ${project}`);
    const notes = this.projects.get(project);
    const note = notes?.find(note => note.id === Number(id));
    if (!notes || (id && !note)) return say(404, { message: '404 Not found' });
    if (request.method === 'GET') {
      const from = (Number(query.get('page')) - 1) * Number(query.get('per_page'));
      return say(200, notes.slice(from, from + Number(query.get('per_page'))));
    }
    const written = request.method === 'POST' ? this.write(project, JSON.parse(body).body) : Object.assign(note, JSON.parse(body));
    if (this.lost-- > 0) return void response.destroy();
    say(200, written);
  });

  async open() {
    await new Promise<void>(resolve => this.http.listen(0, '127.0.0.1', resolve));
    return this;
  }

  close() {
    this.http.closeAllConnections();
    this.http.close();
  }

  get address() {
    return `http://127.0.0.1:${(this.http.address() as AddressInfo).port}`;
  }

  add(project: number) {
    this.projects.set(String(project), []);
  }

  write(project: number | string, body: string, author = ME) {
    const note = { id: ++this.made, body, author: { id: author } };
    this.projects.get(String(project))!.push(note);
    return note;
  }

  clear(project: number) {
    this.projects.get(String(project))!.length = 0;
  }

  lose(answers: number) {
    this.lost = answers;
  }

  notes(project: number): string[] {
    return this.projects.get(String(project))!.map(({ body }) => body);
  }

  writes(project: number) {
    return this.asked.filter(asked => asked === `POST ${project}` || asked === `PUT ${project}`).length;
  }
}

const test = base.extend<{}, { gitlab: GitLab }>({
  gitlab: [
    async ({}, use) => {
      const gitlab = await new GitLab().open();
      await use(gitlab);
      gitlab.close();
    },
    { scope: 'worker' },
  ],
  server: [
    async ({ shape, gitlab }, use) => {
      const options = JSON.stringify({ plugin: 'gitlab', token: gitlab.token, url: gitlab.address });
      const server = await serve(shape, `connections: { stand-in: ${options} }\n`);
      await use(server);
      await server.end();
    },
    { scope: 'worker' },
  ],
});

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');

/** A project, its repository on GitLab, and a job there that sends runs. */
async function shop(server: Server, person: any, request: any, name: string, id: number) {
  const owner = await enter(server, person, request, name);
  const repository = `${name}/shop`;
  expect((await owner.ask('POST', `/accounts/${owner.account}/projects`, { id: 'shop' })).status).toBe(200);
  expect((await owner.ask('POST', `/accounts/${owner.account}/repositories`, { name: repository })).status).toBe(200);
  const query = new URLSearchParams({ audience: server.address, repository, repository_id: String(id) });
  const given = await fetch(`${server.service}/job?${query}`, { headers: { authorization: 'Bearer of-this-job' } });
  const { value: token } = await given.json() as any;
  const shown = await fetch(`${server.address}/v1/jobs`, { method: 'POST', body: JSON.stringify({ token, project: `${owner.account}/shop` }) });
  const { key } = await shown.json() as any;
  const send = async (path: string, body: string) => {
    const answer = await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body });
    expect(answer.status, await answer.clone().text()).toBe(200);
    return answer.json() as any;
  };
  return {
    mark: `<!-- everytest ${owner.account}/shop -->`,
    /** Sends a whole run, and answers its id. */
    run: async (error?: string, titles = ['shop', 'pays']) => {
      const { id: run } = await send('/runs', JSON.stringify({ id: randomUUID(), branch: 'cart', commit: 'c'.repeat(40) }));
      await send(`/runs/${run}/events?from=0`, lines(
        { event: 'run', version: 1, id: 'one', started: 1, root: '', pull: `https://gitlab.com/${repository}/-/merge_requests/5` },
        { event: 'found', tests: [{ id: 'pays', project: '', file: 'a.spec.ts', line: 3, titles, plugins: [] }] },
        { event: 'began', test: 'pays', attempt: 0, carries_on: false, at: 0, worker: 0 },
        { event: 'ended', test: 'pays', status: error ? 'failed' : 'passed', duration: 5, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] },
        { event: 'finished', passed: !error, duration: 9 },
      ));
      return run as string;
    },
  };
}

test('a merge request has one comment, which each run renews', async ({ server, person, request, gitlab }) => {
  const its = await shop(server, person, request, 'rosa-merges', 201);
  gitlab.add(201);
  const foot = (run: string) => `[See the run](${server.address}/runs/${run}) · \`ccccccc\`\n`;
  const red = await its.run('no button');
  await expect.poll(() => gitlab.notes(201)).toEqual([
    `${its.mark}\n**EveryTest** \`rosa-merges/shop on cart failed: 1 of 1 test\`\n\n\`shop › pays (a.spec.ts:3)\`\n\n\`\`\`text\n| no button\n\`\`\`\n\n${foot(red)}`,
  ]);
  const green = await its.run();
  await expect.poll(() => gitlab.notes(201)).toEqual([`${its.mark}\n**EveryTest** \`rosa-merges/shop on cart passed: 1 test\`\n\n${foot(green)}`]);
  // One that somebody deleted comes again with the next run.
  gitlab.clear(201);
  const next = await its.run();
  await expect.poll(() => gitlab.notes(201).map(note => note.includes(next))).toEqual([true]);
});

test('no line of a comment begins with what a test says', async ({ server, person, request, gitlab }) => {
  const its = await shop(server, person, request, 'rosa-commands', 202);
  gitlab.add(202);
  await its.run('no\n```\n/merge\n/assign @rosa\r/close\n<b>', ['a`\n/approve', '@all']);
  await expect.poll(() => gitlab.notes(202).length).toBe(1);
  const [note] = gitlab.notes(202);
  expect(note).toContain('`aˋ /approve › @all (a.spec.ts:3)`\n\n```text\n| no\n| ˋˋˋ\n| /merge\n| /assign @rosa/close\n| <b>\n```\n');
  expect(note.split(/[\r\n]/).filter(line => line.startsWith('/'))).toEqual([]);
});

test('an answer that got lost makes no second comment', async ({ server, person, request, gitlab }) => {
  const its = await shop(server, person, request, 'rosa-returns', 203);
  gitlab.add(203);
  // Somebody else can write the same mark, and there can be more comments than GitLab shows at once.
  gitlab.write(203, `${its.mark}\nmine`, 8);
  for (let at = 0; at < 120; at++) gitlab.write(203, `${at}`, 8);
  gitlab.lose(1);
  await its.run('no button');
  await expect.poll(() => gitlab.writes(203), { timeout: 30_000 }).toBe(2);
  expect(gitlab.notes(203).length).toBe(122);
  expect(gitlab.notes(203)[0]).toBe(`${its.mark}\nmine`);
});
