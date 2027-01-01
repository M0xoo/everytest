# Why the shop of trial/price is not ready in its container: what it did, seen from inside.
cp -r trial/price /tmp/diag && cd /tmp/diag && git init -q .
python3 - <<'P'
s=open('server.mjs').read()
s=s.replace("const pool =", "import { appendFileSync } from 'node:fs';\nconst say = (...all) => appendFileSync('/tmp/seen', `${Date.now() % 1e6} ${all.join(' ')}\\n`);\nsay('begins, PORT', process.env.PORT, 'cwd', process.cwd());\nprocess.on('exit', (code) => say('exit', code));\nprocess.on('uncaughtExceptionMonitor', (error) => say('error', error.message));\nconst pool =",1)
out=[]
for n,l in enumerate(s.split('\n')):
    out.append(l)
    if l.startswith('await pool.query'): out.append(f"say('asked {n}');")
s='\n'.join(out).replace(".listen(process.env.PORT, '127.0.0.1');", ".listen(process.env.PORT, '127.0.0.1', () => say('listens'));").replace("  const url = new URL(request.url", "  say('request', request.url);\n  const url = new URL(request.url",1)
open('server.mjs','w').write(s)
P
timeout 100 /tmp/after/everytest check > /tmp/diag.out 2>&1 &
for n in $(seq 40); do sleep 1; id=$(docker ps -q --filter name=everytest- | while read c; do docker exec $c test -f /tmp/seen && echo $c; done 2>/dev/null | head -1); [ -n "$id" ] && break; done
sleep 6; echo "== seen in the container"; docker exec $id cat /tmp/seen
echo "== listening there"; docker exec $id sh -c 'cat /proc/net/tcp /proc/net/tcp6'
echo "== asked from inside"; docker exec $id node -e "const p=require('fs').readFileSync('/tmp/seen','utf8').match(/PORT (\d+)/)[1]; fetch('http://127.0.0.1:'+p+'/ready',{signal:AbortSignal.timeout(4000)}).then(async a=>console.log(a.status,await a.text()),e=>console.log(String(e),String(e.cause)))"
db=$(docker ps -q --filter ancestor=postgres:17 | head -1); echo "== the database"; docker exec $db psql -U postgres -c 'select state, wait_event, query from pg_stat_activity where datname is not null'; docker logs $db 2>&1 | tail -15
wait; echo "== said"; cat /tmp/diag.out | tail -40
