// A table and a bucket for one server, on servers that talk like DynamoDB and S3. Nothing here asks AWS itself.
import { createHash, createHmac, randomBytes } from 'node:crypto';

const { SELFTEST_DYNAMODB, SELFTEST_S3 } = process.env;
/** Whether both are there. */
export const isThere = Boolean(SELFTEST_DYNAMODB && SELFTEST_S3);
const REGION = 'us-east-1';

/** Who asks, which is in the address of the S3 server. */
function who() {
  const { username, password } = new URL(SELFTEST_S3!);
  return { AWS_ACCESS_KEY_ID: username, AWS_SECRET_ACCESS_KEY: password, AWS_REGION: REGION };
}

const hash = (text: string) => createHash('sha256').update(text).digest('hex');

export async function ask(service: 'dynamodb' | 's3', method: string, path: string, body = '', more: Record<string, string> = {}) {
  const { origin, host } = new URL(service === 's3' ? SELFTEST_S3! : SELFTEST_DYNAMODB!);
  const { AWS_ACCESS_KEY_ID: id, AWS_SECRET_ACCESS_KEY: secret } = who();
  const time = new Date().toISOString().replace(/[-:]|\.\d+/g, '');
  const [name, query = ''] = path.split('?');
  const headers: Record<string, string> = { ...more, host, 'x-amz-content-sha256': hash(body), 'x-amz-date': time };
  const names = Object.keys(headers).sort();
  const whole = [method, name, query, ...names.map(name => `${name}:${headers[name]}`), '', names.join(';'), hash(body)].join('\n');
  const scope = [time.slice(0, 8), REGION, service, 'aws4_request'];
  const text = ['AWS4-HMAC-SHA256', time, scope.join('/'), hash(whole)].join('\n');
  let key: string | Buffer = `AWS4${secret}`;
  for (const part of scope) key = createHmac('sha256', key).update(part).digest();
  const signature = createHmac('sha256', key).update(text).digest('hex');
  const { host: _, ...sent } = headers;
  const authorization = `AWS4-HMAC-SHA256 Credential=${id}/${scope.join('/')}, SignedHeaders=${names.join(';')}, Signature=${signature}`;
  const answer = await fetch(origin + path, { method, headers: { ...sent, authorization }, ...(body ? { body } : {}) });
  const said = await answer.text();
  if (!answer.ok) throw new Error(`${service} answers ${answer.status}: ${said}`);
  return said;
}

export const dynamo = async (action: string, body: object) =>
  JSON.parse(await ask('dynamodb', 'POST', '/', JSON.stringify(body), { 'content-type': 'application/x-amz-json-1.0', 'x-amz-target': `DynamoDB_20120810.${action}` }));

/** Makes both as they have to be, and answers what server.yml says about them. */
export async function place() {
  const name = `everytest-${randomBytes(6).toString('hex')}`;
  const field = (name: string) => ({ AttributeName: name, AttributeType: 'S' });
  await dynamo('CreateTable', {
    TableName: name,
    BillingMode: 'PAY_PER_REQUEST',
    AttributeDefinitions: [field('group'), field('name')],
    KeySchema: [{ AttributeName: 'group', KeyType: 'HASH' }, { AttributeName: 'name', KeyType: 'RANGE' }],
  });
  await ask('s3', 'PUT', `/${name}`);
  await ask('s3', 'PUT', `/${name}?versioning=`, '<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>');
  return {
    name,
    env: who(),
    storage: `storage: { plugin: aws, table: ${name}, endpoint: "${new URL(SELFTEST_DYNAMODB!).origin}" }`,
    files: `files: { plugin: aws, bucket: ${name}, endpoint: "${new URL(SELFTEST_S3!).origin}" }`,
  };
}
