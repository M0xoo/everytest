// Ours, not of the project: says what a callback gets from a promise of the database client in each tool. It always fails, to be printed.
import { prisma } from '@documenso/prisma';
import { seedPendingDocumentWithFullFields } from '@documenso/prisma/seed/documents';
import { seedUser } from '@documenso/prisma/seed/users';
import { test } from '@playwright/test';
import { FieldType } from '@prisma/client';

const show = (name: string, found: any) => `${name}: ${typeof found} ${String(found)} keys [${Object.keys(found ?? {}).slice(0, 6).join()}] id ${typeof found?.id} text ${(JSON.stringify(found) ?? 'none').slice(0, 90)}`;

test('what a callback gets', async () => {
  const { user, team } = await seedUser({ isPersonalOrganisation: true });
  const { document } = await seedPendingDocumentWithFullFields({ owner: user, recipients: ['signer@example.com'], fields: [FieldType.SIGNATURE], teamId: team.id });
  const where = { envelopeId: document.id };
  const lines: string[] = [];
  lines.push(show('awaited', await prisma.envelopeItem.findFirstOrThrow({ where })));
  await prisma.envelopeItem.findFirstOrThrow({ where }).then(async (data) => { lines.push(show('async then', data)); });
  await prisma.envelopeItem.findFirstOrThrow({ where }).then((data) => { lines.push(show('then', data)); });
  await prisma.envelopeItem.findFirst({ where }).then((data) => { lines.push(show('findFirst', data)); });
  await prisma.envelopeItem.findMany({ where }).then((data) => { lines.push(show('findMany', data)); });
  await prisma.envelopeItem.count({ where }).then((data) => { lines.push(show('count', data)); });
  const asked = prisma.envelopeItem.findFirstOrThrow({ where });
  lines.push(`then of it: ${typeof asked.then}`);
  await asked.then((data) => { lines.push(show('kept, then', data)); });
  const native = Promise.resolve(prisma.envelopeItem.findFirstOrThrow({ where }));
  await native.then((data) => { lines.push(show('resolved, then', data)); });
  throw new Error(lines.join(' | '));
});
