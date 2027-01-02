import { randomUUID } from 'node:crypto';
import { CreateBucketCommand, DeleteBucketCommand, DeleteObjectCommand, GetObjectCommand, ListObjectsV2Command, PutObjectCommand, S3Client } from '@aws-sdk/client-s3';
import { afterAll, inject, test as base } from 'vitest';

const address = inject('address');
const credentials = { accessKeyId: 'tester', secretAccessKey: process.env.S3_KEY! };
const client = new S3Client({ endpoint: address, region: 'us-east-1', forcePathStyle: true, credentials });
afterAll(() => client.destroy());

const test = base.extend<{ Bucket: string }>({
  Bucket: async ({}, use) => {
    const Bucket = `test-${randomUUID()}`;
    await client.send(new CreateBucketCommand({ Bucket }));
    await use(Bucket);
    const { Contents = [] } = await client.send(new ListObjectsV2Command({ Bucket }));
    for (const { Key } of Contents) await client.send(new DeleteObjectCommand({ Bucket, Key }));
    await client.send(new DeleteBucketCommand({ Bucket }));
  },
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test.concurrent(`keeps an order, ${i}`, async ({ Bucket, expect }) => {
    await client.send(new PutObjectCommand({ Bucket, Key: 'bills/1.txt', Body: `order ${i}` }));
    const { Body } = await client.send(new GetObjectCommand({ Bucket, Key: 'bills/1.txt' }));
    expect(await Body!.transformToString()).toBe(`order ${i}`);
    expect((await client.send(new ListObjectsV2Command({ Bucket, Prefix: 'bills/' }))).KeyCount).toBe(1);
  });
}
