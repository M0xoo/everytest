// Accounts and teams: who is in them, who may do what, and what is left when somebody or a team goes.
import { type Person, type Server, expect, test } from './team';

interface Somebody {
  id: string;
  /** Asks the server as this person, and answers the status and what it said. */
  ask(method: string, path: string, data?: object): Promise<{ status: number; body: any }>;
}

/** Signs somebody in with the command, and goes on with their token. */
async function enter(server: Server, person: (name: string) => Person, request: any, name: string): Promise<Somebody> {
  const somebody = person(name);
  const { exitCode, stderr } = await somebody.run(['login']);
  expect(exitCode, stderr).toBe(0);
  const authorization = `Bearer ${somebody.token()}`;
  const ask = async (method: string, path: string, data?: object) => {
    const answer = await request.fetch(`${server.address}/v1${path}`, { method, headers: { authorization }, ...(data ? { data } : {}) });
    return { status: answer.status(), body: await answer.json() };
  };
  return { id: (await ask('GET', '/me')).body.id, ask };
}

/** Brings somebody into a team, as its owner and they would. */
async function join(owner: Somebody, team: string, somebody: Somebody, name: string, role: string) {
  const invited = await owner.ask('POST', `/accounts/${team}/invitations`, { who: name, how: 'stand-in', role });
  expect(invited.status).toBe(200);
  expect(await somebody.ask('POST', new URL(invited.body.link).pathname.replace('/join/', '/invitations/'))).toMatchObject({ status: 200 });
}

const secretOf = (link: string) => new URL(link).pathname.split('/').at(-1);

test('everybody has an account of their own, also with a name that is taken or an address', async ({ server, person, request }) => {
  const names: [string, string][] = [['Eva Lu', 'eva-lu'], ['eva lu', 'eva-lu-2'], ['account', 'account-2'], ['---', 'somebody']];
  for (const [name, id] of names) {
    const { body } = await (await enter(server, person, request, name)).ask('GET', '/me');
    expect(body).toMatchObject({ name, accounts: [{ id, name, own: true, role: 'owner', people: 1 }], canMakeTeam: true });
  }
});

test('one person makes one team, with a good name that is free', async ({ server, person, request }) => {
  const ada = await enter(server, person, request, 'ada');
  const grace = await enter(server, person, request, 'grace');
  for (const id of ['', 'Acme', 'a/b', '-', 'v1', 'sign-in', 'a'.repeat(40)]) {
    expect((await ada.ask('POST', '/accounts', { id })).status, id).toBe(400);
  }
  expect(await ada.ask('POST', '/accounts', { id: 'looms', name: 'Looms' })).toMatchObject({ status: 200, body: { id: 'looms', name: 'Looms', role: 'owner' } });
  expect((await ada.ask('POST', '/accounts', { id: 'looms-two' })).body.error).toContain('one person can make one');
  expect((await grace.ask('POST', '/accounts', { id: 'looms' })).body.error).toContain('is taken');
  expect((await ada.ask('GET', '/me')).body).toMatchObject({ accounts: [{ own: true }, { id: 'looms' }], canMakeTeam: false });
  // Both at once is one as well.
  const made = await Promise.all(['a', 'b', 'c', 'd'].map((end) => grace.ask('POST', '/accounts', { id: `cobol-${end}` })));
  expect(made.map(({ status }) => status).sort()).toEqual([200, 409, 409, 409]);
  await ada.ask('DELETE', '/accounts/looms');
  expect((await ada.ask('GET', '/me')).body.canMakeTeam).toBe(true);
});

test('a stranger cannot tell a team from nothing', async ({ server, person, request }) => {
  const owner = await enter(server, person, request, 'olga');
  const stranger = await enter(server, person, request, 'sven');
  await owner.ask('POST', '/accounts', { id: 'hidden' });
  const asked: [string, string, object?][] = [
    ['GET', '/members'],
    ['DELETE', ''],
    ['PATCH', `/members/${owner.id}`, { role: 'viewer' }],
    ['DELETE', `/members/${owner.id}`],
    ['POST', '/invitations', { who: 'sven', how: 'stand-in', role: 'owner' }],
    ['DELETE', '/invitations/a'],
  ];
  for (const [method, path, data] of asked) {
    const there = await stranger.ask(method, `/accounts/hidden${path}`, data);
    const nowhere = await stranger.ask(method, `/accounts/nothing${path}`, data);
    expect(there.status, `${method} ${path}`).toBe(404);
    expect(there.body.error).toBe(nowhere.body.error.replace('nothing', 'hidden'));
  }
  expect((await request.get(`${server.address}/v1/accounts/hidden/members`)).status()).toBe(401);
});

test('only an owner decides who is in a team', async ({ server, person, request }) => {
  const owner = await enter(server, person, request, 'olive');
  await owner.ask('POST', '/accounts', { id: 'rights' });
  for (const [name, role] of [['mia', 'member'], ['vic', 'viewer']]) {
    const somebody = await enter(server, person, request, name);
    await join(owner, 'rights', somebody, name, role);
    const asked: [string, string, object?][] = [
      ['DELETE', ''],
      ['PATCH', `/members/${somebody.id}`, { role: 'owner' }],
      ['PATCH', `/members/${owner.id}`, { role: 'viewer' }],
      ['DELETE', `/members/${owner.id}`],
      ['POST', '/invitations', { who: 'sven', how: 'stand-in', role: 'member' }],
    ];
    for (const [method, path, data] of asked) {
      expect((await somebody.ask(method, `/accounts/rights${path}`, data)).status, `${role}: ${method} ${path}`).toBe(403);
    }
  }
  await owner.ask('POST', '/accounts/rights/invitations', { who: 'sven', how: 'stand-in', role: 'member' });
  const people = (await owner.ask('GET', '/accounts/rights/members')).body;
  expect(people.members.map(({ name, role }) => [name, role])).toEqual([['olive', 'owner'], ['mia', 'member'], ['vic', 'viewer']]);
  expect(people.invitations).toHaveLength(1);
  expect(people.invitations[0].link).toBeUndefined();
  const vic = await enter(server, person, request, 'vic');
  const seen = (await vic.ask('GET', '/accounts/rights/members')).body;
  expect(seen.members).toHaveLength(3);
  expect(seen.invitations).toEqual([]);
});

test('an invitation is for one person, works once, and can be taken back', async ({ server, person, request }) => {
  const owner = await enter(server, person, request, 'ines');
  const ben = await enter(server, person, request, 'ben');
  const eve = await enter(server, person, request, 'eve');
  await owner.ask('POST', '/accounts', { id: 'party', name: 'The party' });
  const invite = async (how = 'stand-in') => (await owner.ask('POST', '/accounts/party/invitations', { who: 'Ben', how, role: 'member' })).body;

  const first = await invite();
  expect(first.link).toContain(`${server.address}/join/party/`);
  const path = `/invitations/party/${secretOf(first.link)}`;
  expect((await ben.ask('GET', path)).body).toEqual({ account: 'party', name: 'The party', by: 'ines', who: 'Ben', how: 'stand-in', role: 'member' });
  expect((await eve.ask('POST', path)).status).toBe(403);
  // The id is no secret, as every owner sees it.
  expect((await ben.ask('POST', `/invitations/party/${first.id}`)).status).toBe(404);
  const accepted = await Promise.all([1, 2, 3, 4].map(() => ben.ask('POST', path)));
  expect(accepted.filter(({ status }) => status === 200)).toHaveLength(1);
  expect((await ben.ask('GET', '/me')).body.accounts[1]).toMatchObject({ id: 'party', role: 'member', people: 2 });

  const second = await invite('mail');
  expect((await ben.ask('POST', `/invitations/party/${secretOf(second.link)}`)).status).toBe(409);
  expect((await owner.ask('DELETE', `/accounts/party/invitations/${second.id}`)).status).toBe(200);
  expect((await eve.ask('POST', `/invitations/party/${secretOf(second.link)}`)).status).toBe(404);
});

test('who is taken out is out at once, and a team always has an owner', async ({ server, person, request }) => {
  const kim = await enter(server, person, request, 'kim');
  const lee = await enter(server, person, request, 'lee');
  const max = await enter(server, person, request, 'max');
  await kim.ask('POST', '/accounts', { id: 'crew' });
  await join(kim, 'crew', lee, 'lee', 'member');
  await join(kim, 'crew', max, 'max', 'viewer');
  expect((await kim.ask('DELETE', `/accounts/crew/members/${kim.id}`)).status).toBe(409);
  expect((await kim.ask('PATCH', `/accounts/crew/members/${kim.id}`, { role: 'member' })).status).toBe(409);
  expect((await kim.ask('DELETE', `/accounts/crew/members/${lee.id}`)).status).toBe(200);
  expect((await lee.ask('GET', '/accounts/crew/members')).status).toBe(404);
  expect((await lee.ask('GET', '/me')).body.accounts).toHaveLength(1);
  // Everybody can leave.
  expect((await max.ask('DELETE', `/accounts/crew/members/${max.id}`)).status).toBe(200);

  await join(kim, 'crew', lee, 'lee', 'owner');
  for (let round = 0; round < 10; round += 1) {
    const left = await Promise.all([kim, lee].map((owner) => owner.ask('PATCH', `/accounts/crew/members/${owner.id}`, { role: 'member' })));
    expect(left.map(({ status }) => status).sort()).toEqual([200, 409]);
    const [stays, went] = left[0].status === 409 ? [kim, lee] : [lee, kim];
    expect((await stays.ask('PATCH', `/accounts/crew/members/${went.id}`, { role: 'owner' })).status).toBe(200);
  }
});

test('nothing of a deleted team opens the next one with its name', async ({ server, person, request }) => {
  const old = await enter(server, person, request, 'otto');
  const pia = await enter(server, person, request, 'pia');
  const next = await enter(server, person, request, 'nora');
  await old.ask('POST', '/accounts', { id: 'phoenix' });
  await join(old, 'phoenix', pia, 'pia', 'owner');
  const { link } = (await old.ask('POST', '/accounts/phoenix/invitations', { who: 'otto@example.com', how: 'mail', role: 'owner' })).body;
  expect((await pia.ask('DELETE', '/accounts/phoenix')).status).toBe(200);
  for (const somebody of [old, pia]) expect((await somebody.ask('GET', '/me')).body.accounts).toHaveLength(1);

  expect((await next.ask('POST', '/accounts', { id: 'phoenix' })).status).toBe(200);
  expect((await old.ask('POST', `/invitations/phoenix/${secretOf(link)}`)).status).toBe(404);
  expect((await pia.ask('GET', '/accounts/phoenix/members')).status).toBe(404);
  expect((await next.ask('GET', '/accounts/phoenix/members')).body.members).toHaveLength(1);
});
