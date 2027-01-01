// The adb server of a phone on which the first app that is started never appears. With `killed` it also says that the app
// has a screen but no process, as Android does when it took the process away.
import { createServer } from 'node:net';

const serial = 'emulator-5600-stand-in';
const okay = Buffer.from('OKAY');
const counted = (text) => text.length.toString(16).padStart(4, '0') + text;
const packet = (kind, data) => {
  const head = Buffer.alloc(5);
  head[0] = kind;
  head.writeUInt32LE(data.length, 1);
  return Buffer.concat([head, data]);
};
const killed = `system_server
    * Hist  #0: ActivityRecord{9c1e02a u0 org.example.shop/.Shop t16}
      packageName=org.example.shop processName=org.example.shop
`;
let starts = 0;

const server = createServer((socket) => {
  let given = Buffer.alloc(0);
  let inShell = false;
  const answer = (service) => {
    if (service === 'host:devices') return socket.end(Buffer.concat([okay, Buffer.from(counted(`${serial}\tdevice\n`))]));
    if (service.startsWith('host:transport:')) return socket.write(okay);
    const command = service.replace(/^shell,v2,raw:/, '');
    if (command === service) return socket.end(Buffer.from(`FAIL${counted('no such service')}`));
    inShell = true;
    socket.write(okay);
    // The settings of the phone, held until the connection ends.
    if (command.includes('everytest-settings')) return socket.write(packet(1, Buffer.from('ready\n')));
    if (command.includes('am start') && ++starts === 1) return;
    const said = command.includes('am start') ? 'Status: ok\n'
      : command.startsWith('date') ? '12-29 12:00:00.000\n'
      : command.includes('dumpsys activity activities') && process.argv[2] === 'killed' ? killed
      : '';
    socket.end(Buffer.concat([packet(1, Buffer.from(said)), packet(3, Buffer.from([0]))]));
  };
  socket.on('error', () => {});
  socket.on('data', (data) => {
    if (inShell) return;
    given = Buffer.concat([given, data]);
    while (given.length >= 4) {
      const end = 4 + parseInt(given.subarray(0, 4).toString(), 16);
      if (given.length < end) return;
      const service = given.subarray(4, end).toString();
      given = given.subarray(end);
      answer(service);
    }
  });
});
server.listen(0, '127.0.0.1', () => console.log(server.address().port));
