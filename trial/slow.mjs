// A proxy that lets through 1.5 MB a second in all.
import http from 'node:http'; import net from 'node:net';
let room = 0, waiting = []; let passed = 0;
setInterval(() => { room = 150_000; const all = waiting; waiting = []; all.forEach(go => go()); }, 100);
http.createServer().on('connect', (request, client) => {
  const [host, port] = request.url.split(':'); const there = net.connect(port, host, () => client.write('HTTP/1.1 200 OK\r\n\r\n'));
  client.pipe(there); there.on('error', () => client.destroy()); client.on('error', () => there.destroy());
  there.on('data', piece => { there.pause(); const go = () => { if (room < 1) return waiting.push(go); room -= piece.length; passed += piece.length; client.write(piece); there.resume(); }; go(); });
  there.on('end', () => client.end());
}).listen(8899, () => console.log('slow'));
setInterval(() => console.log('through the proxy', passed), 20_000).unref();
