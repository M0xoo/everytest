import { test as base, expect } from '@playwright/test';

const more = base.extend({ baseURL: async ({ baseURL }, use) => use(`${baseURL}/more`) });

more('a fixture builds on what the config says', ({ baseURL }) => {
  expect(baseURL).toBe('http://config/more');
});

const most = more.extend({ baseURL: async ({ baseURL }, use) => use(`${baseURL}/most`) });

most('two fixtures build on it', ({ baseURL }) => {
  expect(baseURL).toBe('http://config/more/most');
});

most.describe('a suite with its own', () => {
  most.use({ baseURL: 'http://suite' });

  most('has the last word', ({ baseURL }) => {
    expect(baseURL).toBe('http://suite');
  });
});

most.describe('a suite that builds on it', () => {
  most.use({ baseURL: async ({ baseURL }, use) => use(`${baseURL}/suite`) });

  most('comes last', ({ baseURL }) => {
    expect(baseURL).toBe('http://config/more/most/suite');
  });
});

base.extend({ baseURL: 'http://plain' })('a plain value counts more than the config', ({ baseURL }) => {
  expect(baseURL).toBe('http://plain');
});

const own = base.extend<{ mine: string }>({ mine: ['default', { option: true }] });

own('the config sets an own option', ({ mine }) => {
  expect(mine).toBe('config');
});

own.extend({ mine: async ({ mine }, use) => use(`${mine}+`) })('a fixture builds on an own option', ({ mine }) => {
  expect(mine).toBe('config+');
});

own
  .extend({ mine: async ({ mine }, use) => use(`${mine}+`) })
  .extend<{ mine: string }>({ mine: ['again', { option: true }] })('an option that is declared again starts from the config', ({ mine }) => {
    expect(mine).toBe('config');
  });

base.extend<{ late: string }>({ late: async ({}, use) => use('fixture') })('a fixture that is no option is not for the config', ({ late }) => {
  expect(late).toBe('fixture');
});

base.extend<{ shown: string }>({ shown: async ({ baseURL }, use) => use(`at ${baseURL}`) })('another fixture sees the config', ({ shown }) => {
  expect(shown).toBe('at http://config');
});
