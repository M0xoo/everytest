import { expect, test, type Page } from '@playwright/test';
import { createHash } from 'node:crypto';
import http from 'node:http';

const talk = (page: Page, url: string, say: string) =>
  page.evaluate(
    ([url, say]) =>
      new Promise<string[]>((done) => {
        const seen: string[] = [];
        const socket = new WebSocket(url);
        socket.onopen = () => {
          seen.push('open');
          socket.send(say);
        };
        socket.onmessage = ({ data }) => {
          seen.push(String(data));
          if (data === 'end') socket.close(3001, 'bye');
        };
        socket.onclose = ({ code, reason }) => {
          seen.push(`closed ${code} ${reason}`);
          done(seen);
        };
      }),
    [url, say],
  );

test('the test plays the server', async ({ page }) => {
  const closed: unknown[] = [];
  await page.routeWebSocket('ws://shop.test/live', (ws) => {
    expect(ws.url()).toBe('ws://shop.test/live');
    ws.send('hello');
    ws.onMessage((message) => {
      ws.send(`echo ${message}`);
      ws.send('end');
    });
    ws.onClose((code, reason) => {
      closed.push(code, reason);
      ws.close({ code, reason });
    });
  });
  await page.goto('about:blank');
  expect(await talk(page, 'ws://shop.test/live', 'hi')).toEqual(['open', 'hello', 'echo hi', 'end', 'closed 3001 bye']);
  expect(closed.slice(0, 2)).toEqual([3001, 'bye']);
});

test('the test hangs up', async ({ page }) => {
  await page.routeWebSocket(/shop/, async (ws) => {
    ws.onMessage(() => ws.close({ code: 4000, reason: 'enough' }));
  });
  await page.goto('about:blank');
  expect(await talk(page, 'ws://shop.test/', 'x')).toEqual(['open', 'closed 4000 enough']);
});

test('without a handler the page closes on its own', async ({ page, context }) => {
  await context.routeWebSocket('**/live', (ws) => {
    ws.onMessage(() => ws.send('end'));
  });
  await page.goto('about:blank');
  expect(await talk(page, 'ws://shop.test/live', 'x')).toEqual(['open', 'end', 'closed 3001 bye']);
});

test('bytes', async ({ page }) => {
  await page.routeWebSocket(/shop/, (ws) =>
    ws.onMessage((message) => {
      expect(Buffer.isBuffer(message)).toBe(true);
      ws.send(Buffer.concat([message as Buffer, Buffer.from([9])]));
    }),
  );
  await page.goto('about:blank');
  const got = await page.evaluate(
    () =>
      new Promise((done) => {
        const socket = new WebSocket('ws://shop.test/');
        socket.binaryType = 'arraybuffer';
        socket.addEventListener('open', () => socket.send(new Uint8Array([1, 2])));
        socket.addEventListener('message', ({ data }) => done([...new Uint8Array(data)]));
      }),
  );
  expect(got).toEqual([1, 2, 9]);
});

test.describe('with a server', () => {
  let server: http.Server;
  let port = 0;
  test.beforeAll(async () => {
    server = http.createServer((_, response) => response.setHeader('content-type', 'text/html').end('<b>x</b>'));
    server.on('upgrade', (request, socket) => {
      const key = createHash('sha1')
        .update(`${request.headers['sec-websocket-key']}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
        .digest('base64');
      socket.write(
        `HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${key}\r\n\r\n`,
      );
      socket.on('data', (frame) => {
        if ((frame[0] & 15) === 8)
          return socket.end(Buffer.concat([Buffer.from([0x88, 2]), Buffer.from([3001 >> 8, 3001 & 255])]));
        const length = frame[1] & 127;
        const said = frame.subarray(6, 6 + length).map((byte, at) => byte ^ frame[2 + (at % 4)]);
        const answer = Buffer.from(`server got ${said}`);
        socket.write(Buffer.concat([Buffer.from([0x81, answer.length]), answer]));
      });
      socket.on('error', () => {});
    });
    await new Promise<void>((done) => server.listen(0, done));
    port = (server.address() as any).port;
  });
  test.afterAll(() => {
    server.close();
  });

  test('the test listens in', async ({ page }) => {
    const heard: string[] = [];
    await page.routeWebSocket(`ws://localhost:${port}/`, (ws) => {
      const real = ws.connectToServer();
      ws.onMessage((message) => {
        heard.push(`> ${message}`);
        real.send(`${message}!`);
      });
      real.onMessage((message) => {
        heard.push(`< ${message}`);
        ws.send(message);
        ws.send('end');
      });
    });
    await page.goto(`http://localhost:${port}/`);
    const seen = await talk(page, `ws://localhost:${port}/`, 'hi');
    expect(seen.slice(0, 3)).toEqual(['open', 'server got hi!', 'end']);
    expect(heard).toEqual(['> hi', '< server got hi!']);
  });

  test('other sockets go their way', async ({ page }) => {
    await page.routeWebSocket('ws://nobody.test/', () => {});
    await page.goto(`http://localhost:${port}/`);
    const got = await page.evaluate(
      (port) =>
        new Promise((done) => {
          const socket = new WebSocket(`ws://localhost:${port}/`);
          socket.onopen = () => socket.send('hi');
          socket.onmessage = ({ data }) => done([data, socket.readyState, WebSocket.OPEN]);
        }),
      port,
    );
    expect(got).toEqual(['server got hi', 1, 1]);
  });
});
