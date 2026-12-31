// Ours, not of the project: says what a download of a pending document looks like in each tool. It always fails, to be printed.
import { getEnvelopeItemPdfUrl } from '@documenso/lib/utils/envelope-download';
import { prisma } from '@documenso/prisma';
import { seedPendingDocumentWithFullFields } from '@documenso/prisma/seed/documents';
import { seedUser } from '@documenso/prisma/seed/users';
import { PDF } from '@libpdf/core';
import { test } from '@playwright/test';
import { FieldType } from '@prisma/client';

const begins = (bytes: Uint8Array) => new TextDecoder('latin1').decode(bytes.slice(0, 60));

test('what is downloaded', async () => {
  const { user, team } = await seedUser({ isPersonalOrganisation: true });
  const { document, recipients } = await seedPendingDocumentWithFullFields({ owner: user, recipients: ['signer@example.com'], fields: [FieldType.SIGNATURE], teamId: team.id });
  const token = recipients[0].token;
  const lines: string[] = [];
  const through = await prisma.envelopeItem.findFirstOrThrow({ where: { envelopeId: document.id } }).then(async (data) => {
    const documentUrl = getEnvelopeItemPdfUrl({ type: 'download', envelopeItem: data, token, version: 'signed' });
    lines.push(`address ${documentUrl.split(token).join('T')}, item ${data.id}`);
    return fetch(documentUrl).then(async (res) => {
      lines.push(`status ${res.status}, type ${res.headers.get('content-type')}`);
      return await res.arrayBuffer();
    });
  });
  lines.push(`through ${String(through)}, ${through.byteLength}`);
  const bytes = new Uint8Array(through);
  lines.push(`bytes ${String(bytes).slice(0, 40)}, ${bytes.length} ${bytes.byteLength}, begins ${JSON.stringify(begins(bytes))}`);
  try {
    await PDF.load(bytes);
    lines.push('loads');
  } catch (error) {
    lines.push(`does not load: ${(error as Error).message}`);
  }
  throw new Error(lines.join(' | '));
});
