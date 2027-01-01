# What a passed port does in a container, seen from inside of it.
cp -r trial/price /tmp/diag && cd /tmp/diag && git init -q . 
sed -i 's#run: node server.mjs#run: node look.mjs#' everytest.yml
cat > look.mjs <<'N'
import { connect } from 'node:net';
import { writeFileSync, appendFileSync } from 'node:fs';
const say = (...all) => appendFileSync('/tmp/seen', `${Date.now() % 1e6} ${all.join(' ')}\n`);
const url = new URL(process.env.PASSED);
say('address', url.protocol, url.hostname, url.port, 'PORT', process.env.PORT);
for (const host of ['127.0.0.1', '::1']) {
  const socket = connect({ host, port: Number(url.port) });
  // What a client of Postgres says first to ask for TLS; the answer is one letter.
  socket.on('connect', () => { say(host, 'connected'); socket.write(Buffer.from([0, 0, 0, 8, 4, 210, 22, 47])); });
  socket.on('data', (data) => say(host, 'data', data.toString('hex').slice(0, 60)));
  socket.on('error', (error) => say(host, 'error', error.code));
  socket.on('close', () => say(host, 'close'));
}
const { default: pg } = await import('pg');
const client = new pg.Client({ connectionString: process.env.PASSED });
client.connect().then(() => say('pg connected'), (error) => say('pg', error.message));
setInterval(() => say('alive'), 5000);
N
timeout 70 /tmp/after/everytest check > /tmp/diag.out 2>&1 &
for n in $(seq 30); do sleep 2; id=$(docker ps -q --filter name=everytest- | while read c; do docker exec $c test -f /tmp/seen && echo $c; done 2>/dev/null | head -1); [ -n "$id" ] && break; done
sleep 8; echo "== seen in the container"; docker exec $id cat /tmp/seen
echo "== listening there"; docker exec $id sh -c 'cat /proc/net/tcp /proc/net/tcp6 | grep " 0A "'
echo "== here"; docker ps; ss -ltnp | grep -v "127.0.0.53"
wait; echo "== said"; cat /tmp/diag.out
