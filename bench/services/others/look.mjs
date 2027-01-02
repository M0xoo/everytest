// What a test wrote, read with the service's own client: node look.mjs <service> <address> [queue, topic or bucket]
import { execFileSync } from 'node:child_process';

const [service, given, name] = process.argv.slice(2);
const address = new URL(given.includes('://') ? given : `kafka://${given}`);
const run = (command, args, env) => execFileSync(command, args, { encoding: 'utf8', env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'inherit'] }).trim();
const inside = (args, env = {}) => {
  const id = run('docker', ['ps', '-q', '--filter', `publish=${address.port}`]);
  return run('docker', ['exec', ...Object.keys(env).flatMap((key) => ['-e', key]), id, ...args], env);
};
const at = (port) => Object.assign(new URL(address), { host: `127.0.0.1:${port}` }).href;
const password = decodeURIComponent(address.password);

const LOOK = {
  mysql: () => inside(['mysql', '-h127.0.0.1', '-u', address.username, '-N', address.pathname.slice(1),
    '-e', "SELECT GROUP_CONCAT(IF(total = 7 AND id = 2, 'clean up', CONCAT('order ', total)) ORDER BY id) FROM orders"], { MYSQL_PWD: password }).split(',')[0],
  redis: () => inside(['redis-cli', '--no-auth-warning', '-u', at(6379), 'LINDEX', 'jobs', '0']),
  mongodb: () => {
    const own = new URL(at(27017));
    own.searchParams.set('directConnection', 'true');
    if (name) own.pathname = `/${name}`;
    return inside(['mongosh', '--quiet', own.href, '--eval', "print('order ' + db.orders.findOne({ customer: 'Ada' }).total)"]);
  },
  rabbitmq: () => {
    // A message that was looked at is back in its queue a moment later.
    for (const until = Date.now() + 5000; ; ) {
      try {
        return run('amqp-get', ['-u', address.href, '-q', name ?? 'mails']);
      } catch (error) {
        if (error.status !== 2 || Date.now() > until) throw error;
      }
    }
  },
  kafka: () => run('kcat', ['-C', '-q', '-e', '-b', address.host, '-t', name ?? 'orders']),
  s3: () => run('aws', ['s3', 'cp', '--endpoint-url', address.origin, `s3://${name ?? address.pathname.slice(1)}/bills/1.txt`, '-'],
    { AWS_REGION: 'us-east-1', AWS_ACCESS_KEY_ID: address.username || 'tester', AWS_SECRET_ACCESS_KEY: password || process.env.S3_KEY }),
};
console.log(LOOK[service]());
