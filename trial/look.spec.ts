// Ours, not of the project: says what a download of a pending document looks like in each tool. It always fails, to be printed.
import { getEnvelopeItemPdfUrl } from '@documenso/lib/utils/envelope-download';
import { prisma } from '@documenso/prisma';
import { seedPendingDocumentWithFullFields } from '@documenso/prisma/seed/documents';
import { seedUser } from '@documenso/prisma/seed/users';
import { PDF } from '@libpdf/core';
import { test } from '@playwright/test';
import { FieldType } from '@prisma/client';

const said = (name: string, bytes: Uint8Array) => `${name}: ${bytes.length} bytes, begins ${JSON.stringify(Buffer.from(bytes).toString('latin1').slice(0, 90))}`;
const loads = async (bytes: Uint8Array) => {
  try {
    await PDF.load(bytes);
    return 'loads';
  } catch (error) {
    return `does not load: ${(error as Error).message}`;
  }
};

test('what is downloaded', async () => {
  const { user, team } = await seedUser({ isPersonalOrganisation: true });
  const { document, recipients } = await seedPendingDocumentWithFullFields({ owner: user, recipients: ['signer@example.com'], fields: [FieldType.SIGNATURE], teamId: team.id });
  const token = recipients[0].token;
  const lines: string[] = [];
  const item = await prisma.envelopeItem.findFirstOrThrow({ where: { envelopeId: document.id } });
  const address = getEnvelopeItemPdfUrl({ type: 'download', envelopeItem: item, token, version: 'signed' });
  lines.push(`address ${address.replaceAll(token, 'T').replaceAll(item.id, 'I')}`);
  const answer = await fetch(address);
  lines.push(`status ${answer.status}, type ${answer.headers.get('content-type')}, encoding ${answer.headers.get('content-encoding')}, length ${answer.headers.get('content-length')}`);
  const plain = new Uint8Array(await answer.arrayBuffer());
  lines.push(said('plain', plain), await loads(plain));
  const inside: string[] = [];
  const through = await prisma.envelopeItem.findFirstOrThrow({ where: { envelopeId: document.id } }).then(async (data) => {
    const documentUrl = getEnvelopeItemPdfUrl({ type: 'download', envelopeItem: data, token, version: 'signed' });
    inside.push(`same address ${documentUrl === address}`);
    return fetch(documentUrl).then(async (res) => await res.arrayBuffer());
  });
  lines.push(...inside, `through is ${Object.prototype.toString.call(through)}, byteLength ${through.byteLength}`);
  const later = new Uint8Array(through);
  lines.push(said('through', later), await loads(later));
  throw new Error(lines.join(' | '));
});
