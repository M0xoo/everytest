// What stays open at a service as long as a branch fails, written by the plugins `jira`, `linear` and `pagerduty`, and the mails
// of the plugin `email`. All services are stand-ins here.
import { randomUUID } from 'node:crypto';
import { type Server as Http, createServer } from 'node:http';
import { type AddressInfo, type Server as Tcp, createServer as listen } from 'node:net';
import { type Server, enter, expect, serve, test as base } from './team';

/** What happens to the next message that changes something: it is heard and not answered, or it is not taken. */
type Fault = 'lost' | 'refused';

/** Each test has a place of its own there: a project in Jira, a team in Linear, or a service in PagerDuty. */
class Services {
  readonly token = randomUUID();
  private readonly issues: any[] = [];
  private readonly events: any[] = [];
  private readonly faults = new Map<string, Fault[]>();
  private readonly asked: string[] = [];
  private held: Promise<void> | undefined;
  private letGo = () => {};
  private readonly http: Http = createServer(async (request, response) => {
    let text = '';
    for await (const piece of request) text += piece;
    const body = text ? JSON.parse(text) : {};
    const { pathname } = new URL(request.url!, 'http://x');
    const say = (status: number, said?: object) => void response.writeHead(status, { 'content-type': 'application/json' }).end(said && JSON.stringify(said));
    /** Does it and says so, unless something is to go wrong. */
    const change = async (place: string, does: () => void, status: number, said?: object) => {
      this.asked.push(place);
      await this.held;
      const fault = this.faults.get(place)?.shift();
      if (fault === 'refused') return say(400, { errors: { summary: 'not like this' } });
      does();
      if (fault === 'lost') return void response.destroy();
      say(status, said);
    };
    if (pathname === '/v2/enqueue') return change(body.routing_key, () => this.events.push(body), 202, { status: 'success' });
    if (pathname === '/graphql') {
      if (request.headers.authorization !== this.token) return say(400, { errors: [{ message: 'not you' }] });
      return this.linear(body, change, said => say(200, { data: said }));
    }
    if (request.headers.authorization !== `Basic ${btoa(`rosa@acme.example:${this.token}`)}`) return say(401, {});
    const path = pathname.replace('/rest/api/3/', '');
    const state = (is_done: boolean) => ({ statusCategory: { key: is_done ? 'done' : 'new' } });
    if (path === 'search/jql') {
      const label = body.jql.match(/^labels = "([\w-]+)"$/)[1];
      return say(200, { issues: this.issues.filter(issue => issue.labels?.includes(label)).map(({ id }) => ({ id })) });
    }
    if (path === 'issue') {
      const { project, issuetype, labels, summary, description } = body.fields;
      const issue = { id: String(this.issues.length + 1), place: project.key, kind: issuetype.name, labels, title: summary, description, is_done: false };
      return change(project.key, () => this.issues.push(issue), 201, { id: issue.id });
    }
    const [, id, moves] = path.match(/^issue\/(\d+)(\/transitions)?$/)!;
    const issue = this.issues.find(issue => issue.id === id);
    if (!issue) return say(404, {});
    if (!moves) return say(200, { fields: { status: state(issue.is_done) } });
    if (request.method === 'GET') return say(200, { transitions: [{ id: '11', to: state(false) }, { id: '31', to: state(true) }] });
    return change(issue.place, () => (issue.is_done = body.transition.id === '31'), 204);
  });

  private linear({ query, variables }: any, change: any, say: (said: object) => void) {
    if (query.includes('teams(')) {
      const states = [['done late', 'completed', 2], ['done', 'completed', 1], ['to do', 'unstarted', 1]].map(([id, type, position]) => ({ id, type, position }));
      return say({ teams: { nodes: [{ id: variables.team, states: { nodes: states } }] } });
    }
    const issue = this.issues.find(issue => issue.id === (variables.key ?? variables.issue));
    if (query.includes('issues(')) return say({ issues: { nodes: issue ? [{ state: { type: issue.is_done ? 'completed' : 'unstarted' } }] : [] } });
    if (query.includes('issueUpdate')) return change(issue.place, () => (issue.is_done = variables.state === 'done'), 200, { data: { issueUpdate: { success: true } } });
    const { id, teamId: place, title, description } = variables.issue;
    return change(place, () => this.issues.push({ id, place, title, description, is_done: false }), 200, { data: { issueCreate: { success: true } } });
  }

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

  fail(place: string, ...faults: Fault[]) {
    this.faults.set(place, faults);
  }

  hold() {
    this.held = new Promise(resolve => (this.letGo = resolve));
  }

  release() {
    this.letGo();
  }

  /** How often somebody wanted to change something. */
  asks(place: string) {
    return this.asked.filter(asked => asked === place).length;
  }

  in(place: string): any[] {
    return structuredClone(this.issues.filter(issue => issue.place === place));
  }

  /** As a person does it. */
  finish(place: string) {
    for (const issue of this.issues.filter(issue => issue.place === place)) issue.is_done = true;
  }

  heard(place: string): any[] {
    return structuredClone(this.events.filter(event => event.routing_key === place));
  }
}

/** A mail server that only keeps what it gets. */
class Mails {
  private readonly mails: string[] = [];
  private lost = 0;
  private readonly tcp: Tcp = listen(socket => {
    let [text, mail, is_mail] = ['', '', false];
    socket.on('error', () => {});
    socket.write('220 here\r\n');
    socket.on('data', piece => {
      text += piece;
      for (let end = text.indexOf('\r\n'); end >= 0; end = text.indexOf('\r\n')) {
        const line = text.slice(0, end);
        text = text.slice(end + 2);
        if (is_mail && line !== '.') {
          mail += `${line}\n`;
          continue;
        }
        if (is_mail) {
          this.mails.push(mail);
          [mail, is_mail] = ['', false];
          if (this.lost-- > 0) return void socket.destroy();
        } else if (line === 'DATA') {
          is_mail = true;
          socket.write('354 go on\r\n');
          continue;
        } else if (line.startsWith('RCPT')) mail += `${line}\n`;
        socket.write(line === 'QUIT' ? '221 bye\r\n' : '250 ok\r\n');
      }
    });
  });

  async open() {
    await new Promise<void>(resolve => this.tcp.listen(0, '127.0.0.1', resolve));
    return this;
  }

  close() {
    this.tcp.close();
  }

  get port() {
    return (this.tcp.address() as AddressInfo).port;
  }

  lose(answers: number) {
    this.lost = answers;
  }

  all(): string[] {
    return [...this.mails];
  }
}

const INCIDENTS = ['opens', 'loses', 'waits', 'others'];
const ISSUES = ['writes', 'repeats', 'reopens'];

const test = base.extend<{}, { services: Services; mails: Mails }>({
  mails: [
    async ({}, use) => {
      const mails = await new Mails().open();
      await use(mails);
      mails.close();
    },
    { scope: 'worker' },
  ],
  services: [
    async ({}, use) => {
      const services = await new Services().open();
      await use(services);
      services.close();
    },
    { scope: 'worker' },
  ],
  server: [
    async ({ shape, services: { address, token }, mails }, use) => {
      const email = { plugin: 'email', server: '127.0.0.1', port: mails.port, from: 'EveryTest <tests@acme.example>', to: ['rosa@acme.example', 'Team <team@acme.example>'] };
      const alerts = Object.fromEntries([
        ['email', { ...email, watch: ['rosa-reads/shop'] }],
        ...INCIDENTS.map(name => [`pagerduty-${name}`, { plugin: 'pagerduty', watch: [`rosa-${name}/shop`], key: name, url: address }]),
        ...ISSUES.flatMap(name => [
          [`jira-${name}`, { plugin: 'jira', watch: [`jira-${name}/shop`], url: address, user: 'rosa@acme.example', token, project: `jira-${name}` }],
          [`linear-${name}`, { plugin: 'linear', watch: [`linear-${name}/shop`], url: `${address}/graphql`, key: token, team: `linear-${name}` }],
        ]),
      ]);
      const server = await serve(shape, `alerts: ${JSON.stringify(alerts)}\n`);
      await use(server);
      await server.end();
    },
    { scope: 'worker' },
  ],
});

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');

/** A project, and what sends its runs. */
async function shop(server: Server, person: any, request: any, name: string) {
  const owner = await enter(server, person, request, name);
  expect((await owner.ask('POST', `/accounts/${owner.account}/projects`, { id: 'shop' })).status).toBe(200);
  const { key } = (await owner.ask('POST', `/accounts/${owner.account}/keys`, { name: 'CI', project: 'shop' })).body;
  const send = async (path: string, body: string) => {
    const answer = await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body });
    expect(answer.status, await answer.clone().text()).toBe(200);
    return answer.json() as any;
  };
  const begin = async (branch = 'main') => (await send('/runs', JSON.stringify({ id: randomUUID(), branch, commit: 'c'.repeat(40) }))).id as string;
  const end = (run: string, error?: string, { titles = ['shop', 'pays'], pull }: { titles?: string[]; pull?: string } = {}) =>
    send(`/runs/${run}/events?from=0`, lines(
      { event: 'run', version: 1, id: 'one', started: 1, root: '', ...(pull ? { pull } : {}) },
      { event: 'found', tests: [{ id: 'pays', project: '', file: 'a.spec.ts', line: 3, titles, plugins: [] }] },
      { event: 'began', test: 'pays', attempt: 0, carries_on: false, at: 0, worker: 0 },
      { event: 'ended', test: 'pays', status: error ? 'failed' : 'passed', duration: 5, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] },
      { event: 'finished', passed: !error, duration: 9 },
    ));
  return {
    begin,
    end,
    /** Sends a whole run of `main`, and answers its id. */
    run: async (error?: string, titles?: string[]) => {
      const run = await begin();
      await end(run, error, { titles });
      return run;
    },
  };
}

const acts = (events: any[]) => events.map(event => event.event_action);
/** Longer than the server waits before it tries again. */
const wait = () => new Promise(resolve => setTimeout(resolve, 17_000));

test('an incident is open from the first failure of a branch until it passes', async ({ server, person, request, services }) => {
  const its = await shop(server, person, request, 'rosa-opens');
  await its.run();
  const red = await its.run('no button');
  await expect.poll(() => services.heard('opens').length).toBe(1);
  await its.run('no button');
  await its.run();
  await expect.poll(() => services.heard('opens').length).toBe(2);
  await its.run();
  await its.run('no cart');
  await expect.poll(() => acts(services.heard('opens'))).toEqual(['trigger', 'resolve', 'trigger']);
  const [first, over, second] = services.heard('opens');
  expect(first).toEqual({
    routing_key: 'opens',
    dedup_key: expect.stringMatching(/^[\da-f]{8}-[\da-f]{4}-4[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/),
    event_action: 'trigger',
    payload: {
      summary: 'rosa-opens/shop on main failed: 1 of 1 test',
      source: 'rosa-opens/shop',
      severity: 'error',
      custom_details: { commit: 'c'.repeat(40), failures: ['shop › pays (a.spec.ts:3): no button'] },
    },
    client: 'EveryTest',
    client_url: `${server.address}/runs/${red}`,
  });
  expect(over).toEqual({ routing_key: 'opens', dedup_key: first.dedup_key, event_action: 'resolve' });
  expect(second.dedup_key).not.toBe(first.dedup_key);
});

test('what got lost is told again with the same key, and what is refused with the next failure', async ({ server, person, request, services }) => {
  test.setTimeout(90_000);
  const its = await shop(server, person, request, 'rosa-loses');
  services.fail('loses', 'refused');
  await its.run('no button');
  await expect.poll(() => services.asks('loses')).toBe(1);
  await wait();
  expect(services.asks('loses')).toBe(1);
  services.fail('loses', 'lost');
  await its.run('no button');
  await expect.poll(() => services.heard('loses').length, { timeout: 30_000 }).toBe(2);
  const [one, other] = services.heard('loses');
  expect(other).toEqual(one);
});

test('a failure while the last incident is being closed opens a new one, and a late end of an old run does nothing', async ({ server, person, request, services }) => {
  const its = await shop(server, person, request, 'rosa-waits');
  const old = await its.begin();
  await its.run('no button');
  await expect.poll(() => services.heard('waits').length).toBe(1);
  const [green, red] = [await its.begin(), await its.begin()];
  services.hold();
  // Where a server only goes on while it answers, this answer waits for the service.
  const first = its.end(green);
  try {
    await expect.poll(() => services.asks('waits')).toBe(2);
    await its.end(red, 'no cart');
    expect(services.asks('waits')).toBe(2);
  } finally {
    services.release();
  }
  await first;
  await expect.poll(() => acts(services.heard('waits')), { timeout: 20_000 }).toEqual(['trigger', 'resolve', 'trigger']);
  const keys = services.heard('waits').map(event => event.dedup_key);
  expect(keys[1]).toBe(keys[0]);
  expect(keys[2]).not.toBe(keys[0]);
  await its.run();
  await expect.poll(() => services.heard('waits').length).toBe(4);
  await its.end(old, 'no button');
  await its.run();
  const last = await its.run('no shop');
  const opened = () => services.heard('waits').filter(event => event.client_url).map(event => event.client_url.split('/').pop());
  await expect.poll(() => opened().pop()).toBe(last);
  expect(opened().slice(1)).toEqual([red, last]);
});

test('only the branch itself raises an alert, not a pull request or another branch', async ({ server, person, request, services }) => {
  const its = await shop(server, person, request, 'rosa-others');
  await its.end(await its.begin('cart'), 'no button');
  // The branch of a fork can be called main too.
  await its.end(await its.begin(), 'no button', { pull: 'https://git.example/acme/shop/pull/7' });
  const red = await its.run('no button');
  await expect.poll(() => services.heard('others').map(event => event.client_url)).toEqual([`${server.address}/runs/${red}`]);
  await its.end(await its.begin(), undefined, { pull: 'https://git.example/acme/shop/pull/8' });
  await its.run();
  await expect.poll(() => acts(services.heard('others'))).toEqual(['trigger', 'resolve']);
});

const title = (service: string, name: string) => `${service}-${name}/shop on main failed: 1 of 1 test`;
const shown = {
  jira: (page: string) => ({
    kind: 'Task',
    labels: [expect.stringMatching(/^everytest-[\da-f-]{36}$/)],
    description: {
      type: 'doc',
      version: 1,
      content: [
        { type: 'paragraph', content: [{ type: 'text', text: 'shop › `pays` @all (a.spec.ts:3)' }] },
        { type: 'codeBlock', content: [{ type: 'text', text: 'no\n```\n[button](http://evil.example)' }] },
        {
          type: 'paragraph',
          content: [{ type: 'text', text: 'See the run', marks: [{ type: 'link', attrs: { href: page } }] }, { type: 'text', text: ' · ccccccc' }],
        },
      ],
    },
  }),
  linear: (page: string) => ({
    description: `\`shop › ˋpaysˋ @all (a.spec.ts:3)\`\n\n\`\`\`text\nno\nˋˋˋ\n[button](http://evil.example)\n\`\`\`\n\n[See the run](${page}) · \`ccccccc\`\n`,
  }),
};

for (const service of ['jira', 'linear'] as const) {
  test(`${service}: an issue says what failed, and is done when it passes`, async ({ server, person, request, services }) => {
    const place = `${service}-writes`;
    const its = await shop(server, person, request, place);
    const red = await its.run('no\n```\n[button](http://evil.example)', ['shop', '`pays` @all']);
    await expect.poll(() => services.in(place)).toMatchObject([
      { title: title(service, 'writes'), is_done: false, ...shown[service](`${server.address}/runs/${red}`) },
    ]);
    await its.run();
    await expect.poll(() => services.in(place).map(issue => issue.is_done)).toEqual([true]);
    await its.run('no cart');
    await expect.poll(() => services.in(place).map(issue => issue.is_done)).toEqual([true, false]);
  });

  test(`${service}: an answer that got lost makes no second issue, and what a person closed stays closed`, async ({ server, person, request, services }) => {
    test.setTimeout(90_000);
    const place = `${service}-repeats`;
    const its = await shop(server, person, request, place);
    services.fail(place, 'lost');
    await its.run('no button');
    await expect.poll(() => services.in(place).length).toBe(1);
    await wait();
    expect(services.in(place).length).toBe(1);
    services.finish(place);
    await its.run('no button');
    await its.run();
    await its.run('no cart');
    await expect.poll(() => services.in(place).map(issue => issue.is_done)).toEqual([true, false]);
    expect(services.asks(place)).toBe(2);
  });

  test(`${service}: an issue is open again if it fails before anybody knows that it was closed`, async ({ server, person, request, services }) => {
    const place = `${service}-reopens`;
    const its = await shop(server, person, request, place);
    await its.run('no button');
    await expect.poll(() => services.in(place).length).toBe(1);
    services.fail(place, 'lost');
    await its.run();
    await expect.poll(() => services.in(place)[0].is_done).toBe(true);
    await its.run('no cart');
    await expect.poll(() => services.in(place).map(issue => issue.is_done)).toEqual([false]);
  });
}

test('a mail says what failed, and another one that it passes again', async ({ server, person, request, mails }) => {
  test.setTimeout(60_000);
  const its = await shop(server, person, request, 'rosa-reads');
  mails.lose(1);
  const red = await its.run('no button\n.\nRCPT TO:<eve@evil.example>', ['shop', 'pays\r\nBcc: eve@evil.example']);
  await expect.poll(() => mails.all().length, { timeout: 30_000 }).toBe(2);
  const [mail, again] = mails.all();
  const id = (mail: string) => mail.match(/^Message-ID: (.+)$/m)![1];
  // Mail programs show one with the same id once.
  expect(id(again)).toBe(id(mail));
  const [head, text] = mail.split(/\n\n(.*)/s);
  expect(head).toContain('RCPT TO:<rosa@acme.example>\nRCPT TO:<team@acme.example>\n');
  expect(head).toContain('\nSubject: rosa-reads/shop on main failed: 1 of 1 test\n');
  expect(head).not.toContain('evil');
  expect(text).toContain('rosa-reads/shop on main failed: 1 of 1 test\n\nshop');
  expect(text).toContain(`\n    no button\n    .\n    RCPT TO:<eve@evil.example>\n\nSee the run: ${server.address}/runs/${red}\n`);
  await its.run('no button');
  await its.run();
  await expect.poll(() => mails.all().length).toBe(3);
  const over = mails.all()[2];
  expect(over).toContain('\nSubject: rosa-reads/shop on main passed: 1 test\n');
  const streak = (mail: string) => mail.match(/^References: (.+)$/m)![1];
  expect(streak(over)).toBe(streak(mail));
  expect(id(over)).not.toBe(id(mail));
});
