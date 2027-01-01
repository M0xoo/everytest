// What tests ask of Node: tasks, files, programs and requests.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { appendFile, mkdir, readFile, writeFile } from 'node:fs/promises';
import { Agent as HttpAgent, request as httpRequest, STATUS_CODES } from 'node:http';
import { Agent as HttpsAgent, request as httpsRequest } from 'node:https';
import { dirname, extname, join, relative, resolve } from 'node:path';
import { runInNewContext } from 'node:vm';
import { brotliDecompressSync, gunzipSync, inflateSync } from 'node:zlib';

const LATE = Symbol('late');
const within = (promise, ms) => {
  let timer;
  return Promise.race([promise, new Promise((done) => (timer = setTimeout(done, ms, LATE)))]).finally(() => clearTimeout(timer));
};

export const runTask = async ({ tasks, path }, { name, given, isGiven, timeout }) => {
  const place = `\n\nFix this in your setupNodeEvents method here:\n${path}`;
  const task = tasks[name];
  if (!task) return { problem: `The task '${name}' was not handled in the setupNodeEvents method. The following tasks are registered: ${Object.keys(tasks).join(', ')}${place}` };
  let value;
  try {
    value = await within(Promise.resolve(isGiven ? task(given) : task()), timeout);
  } catch (error) {
    return { problem: `> ${error?.message ?? error}` };
  }
  if (value === LATE) return { isLate: true };
  if (value === undefined) return { problem: `The task '${name}' returned undefined. You must return a value, null, or a promise that resolves to a value or null to indicate that the task was handled.\n\nThe task handler was:\n\n${task}${place}` };
  return { value };
};

const IS_WINDOWS = process.platform === 'win32';

export const runProgram = ({ root }, { program, env, timeout }) =>
  new Promise((done) => {
    const child = spawn(program, { shell: process.env.SHELL || true, cwd: root, env: { ...process.env, ...env }, detached: !IS_WINDOWS, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
    const said = { stdout: '', stderr: '' };
    for (const name of ['stdout', 'stderr']) child[name].setEncoding('utf8').on('data', (text) => (said[name] += text));
    const timer = setTimeout(() => {
      try {
        if (IS_WINDOWS) spawnSync('taskkill', ['/pid', String(child.pid), '/T', '/F']);
        else process.kill(-child.pid);
      } catch {
        // It ended just now.
      }
      done({ isLate: true });
    }, timeout);
    const over = (exitCode) => {
      clearTimeout(timer);
      done({ stdout: said.stdout.replace(/\r?\n$/, ''), stderr: said.stderr.replace(/\r?\n$/, ''), exitCode });
    };
    child.on('error', (error) => {
      said.stderr += error.message;
      over(127);
    });
    child.on('close', (code) => over(code ?? 1));
  });

const inBytes = (buffer) => ({ bytes: buffer.toString('base64') });

export const readForTest = async ({ root }, { path, encoding, isGiven }) => {
  const whole = resolve(root, path);
  try {
    const buffer = await readFile(whole);
    if (isGiven && encoding === null) return inBytes(buffer);
    const text = buffer.toString(encoding ?? 'utf8');
    return { path: whole, value: whole.endsWith('.json') && (!isGiven || encoding === 'utf8') ? JSON.parse(text) : text };
  } catch (error) {
    return error.code === 'ENOENT' ? { isMissing: true, path: whole } : { problem: error.message, path: whole };
  }
};

export const writeForTest = async ({ root }, { path, encoding, flag, text, bytes }) => {
  const whole = resolve(root, path);
  try {
    await mkdir(dirname(whole), { recursive: true });
    const what = bytes === undefined ? text : Buffer.from(bytes, 'base64');
    await (flag.startsWith('a') ? appendFile : writeFile)(whole, what, { encoding: encoding ?? undefined, flag });
    return { path: whole };
  } catch (error) {
    return { problem: error.message, path: whole };
  }
};

const KINDS = ['.json', '.js', '.coffee', '.html', '.txt', '.csv', '.png', '.jpg', '.jpeg', '.gif', '.tif', '.tiff', '.zip'];
const PICTURES = ['.png', '.jpg', '.jpeg', '.gif', '.tif', '.tiff', '.zip'];

export const readFixture = async ({ root, config }, { path, encoding, isGiven }) => {
  const wanted = resolve(config.fixturesFolder, path);
  const whole = extname(wanted) && existsSync(wanted) ? wanted : KINDS.map((kind) => wanted + kind).find((one) => existsSync(one));
  if (!whole) return { isMissing: true, shown: relative(root, wanted) };
  const buffer = await readFile(whole);
  if (isGiven && encoding === null) return inBytes(buffer);
  if (isGiven && encoding) return { value: buffer.toString(encoding) };
  const kind = extname(whole);
  if (PICTURES.includes(kind)) return { value: buffer.toString('base64') };
  const text = buffer.toString('utf8').replace(/^\ufeff/, '');
  try {
    if (kind === '.json') return { value: JSON.parse(text) };
    if (kind === '.js') return { value: asScript(text) };
  } catch (error) {
    return { problem: `'${path}' is not valid ${kind.slice(1).toUpperCase()}.\n${error.message}` };
  }
  return { value: text };
};
/** A fixture in JavaScript is one value, with or without brackets, or a module that has one. */
const asScript = (text) => {
  try {
    return runInNewContext(`(${text.trim().replace(/;$/, '')})`);
  } catch {
    const module = { exports: {} };
    runInNewContext(text, { module, exports: module.exports });
    return module.exports;
  }
};

// --- requests ---

const agents = { 'http:': new HttpAgent({ keepAlive: true }), 'https:': new HttpsAgent({ keepAlive: true, rejectUnauthorized: false }) };
const once = (url, { method, headers, body, timeout }) =>
  new Promise((done, fail) => {
    const send = url.protocol === 'https:' ? httpsRequest : httpRequest;
    const asked = send(url, { method, headers, agent: agents[url.protocol], timeout }, (response) => {
      const parts = [];
      response.on('data', (part) => parts.push(part));
      response.on('end', () => done({ response, body: Buffer.concat(parts) }));
      response.on('error', fail);
    });
    asked.on('timeout', () => asked.destroy(Object.assign(new Error('late'), { isLate: true })));
    asked.on('error', fail);
    asked.end(body);
  });

const unpacked = (body, encoding) => {
  if (!body.length) return body;
  if (encoding === 'gzip') return gunzipSync(body);
  if (encoding === 'deflate') return inflateSync(body);
  return encoding === 'br' ? brotliDecompressSync(body) : body;
};
/** A server that is at none of the addresses of a host has an error for each of them, and up to 13 the last one was told. */
const problemOf = (error, major) => {
  const one = major < 14 ? (error.errors?.at(-1) ?? error) : error;
  return one.message ? `${one.name}: ${one.message}` : one.name;
};

/** Why nothing can be had from an address, if so. */
export const whyNot = async (url, major) => {
  try {
    await once(new URL(url), { method: 'GET', headers: {}, timeout: 5000 });
    return null;
  } catch (error) {
    return problemOf(error, major);
  }
};

const readAsJson = (text) => {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
};

/** `jar` reads and keeps the cookies of the browser. */
export const request = async (jar, userAgent, given) => {
  const started = Date.now();
  const all = [];
  const redirects = [];
  let { method } = given;
  let body = given.body.bytes === undefined ? given.body.text : Buffer.from(given.body.bytes, 'base64');
  let url = new URL(given.url);
  const own = Object.fromEntries(Object.entries(given.headers).filter(([, value]) => value !== undefined && value !== null));
  const has = (name) => Object.keys(own).some((one) => one.toLowerCase() === name);
  const auth = given.auth ?? (url.username ? { user: decodeURIComponent(url.username), pass: decodeURIComponent(url.password) } : null);
  for (let turn = 0; ; turn++) {
    const headers = { Connection: 'keep-alive' };
    if (!has('user-agent')) headers['user-agent'] = userAgent;
    if (!has('accept')) headers.accept = '*/*';
    if (given.gzip && !has('accept-encoding')) headers['accept-encoding'] = 'gzip, deflate';
    if (auth) headers.authorization = auth.bearer ? `Bearer ${auth.bearer}` : `Basic ${Buffer.from(`${auth.user ?? auth.username ?? ''}:${auth.pass ?? auth.password ?? ''}`).toString('base64')}`;
    const cookies = await jar.read(url.href);
    if (cookies && !has('cookie')) headers.cookie = cookies;
    if (body !== undefined && given.body.type && !has('content-type')) headers['content-type'] = given.body.type;
    if (body !== undefined) headers['content-length'] = Buffer.byteLength(body);
    Object.assign(headers, own);
    let answer;
    for (const pause of given.retryOnNetworkFailure ? [0, 100, 200, 200] : [0]) {
      if (pause) await new Promise((next) => setTimeout(next, pause));
      try {
        answer = url.origin === given.files?.origin ? answerOf(given.files.folder, url) : await once(url, { method, headers, body, timeout: given.timeout });
        break;
      } catch (error) {
        answer = error;
      }
      if (answer.isLate) return { late: true };
    }
    if (answer instanceof Error) return { problem: problemOf(answer, given.major) };
    const { response } = answer;
    await jar.write(url.href, [response.headers['set-cookie'] ?? []].flat());
    const text = unpacked(answer.body, response.headers['content-encoding']);
    const { location } = response.headers;
    const entry = { 'Request Headers': headers, 'Request URL': url.href, 'Request Body': typeof body === 'string' ? body : null, 'Response Headers': response.headers, 'Response Status': response.statusCode, 'Response Body': given.encoding === 'binary' ? null : text.toString() };
    all.push(entry);
    if (/json/.test(given.body?.type)) entry['Response Body'] = readAsJson(entry['Response Body']);
    if (location && response.statusCode >= 300 && response.statusCode < 400 && given.followRedirect && turn < 20) {
      url = new URL(location, url);
      redirects.push(`${response.statusCode}: ${url.href}`);
      if (![307, 308].includes(response.statusCode) && method !== 'HEAD') [method, body] = ['GET', undefined];
      continue;
    }
    const status = response.statusCode;
    const result = {
      allRequestResponses: all, headers: response.headers, status, statusText: STATUS_CODES[status] ?? response.statusMessage, isOkStatusCode: status >= 200 && status < 400, requestHeaders: headers, ...(typeof body === 'string' && { requestBody: body }), duration: Date.now() - started,
      ...(redirects.length && { redirects }), ...(location && status >= 300 && status < 400 && { redirectedToUrl: new URL(location, url).href }),
    };
    if (given.encoding === null) return { ...result, bytes: text.toString('base64') };
    const plain = text.toString(given.encoding ?? 'utf8');
    result.body = plain;
    if (/^\s*[[{"\dtfn-]/.test(plain) && given.encoding !== 'binary') {
      try {
        result.body = JSON.parse(plain);
      } catch {
        // It is text.
      }
    }
    return result;
  }
};

const TYPES = { '.html': 'text/html', '.htm': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg', '.gif': 'image/gif', '.ico': 'image/x-icon', '.txt': 'text/plain', '.woff2': 'font/woff2' };
const answerOf = (folder, url) => {
  const { status, body, type, location } = fileFor(folder, url);
  return { response: { statusCode: status, headers: { 'content-type': type, ...(location && { location }) } }, body };
};
/** Answers with files, for projects that open pages without a server. */
export const fileFor = (folder, url) => {
  const { pathname, search } = new URL(url);
  const path = join(folder, decodeURIComponent(pathname));
  // A page finds what is beside it only from its own folder.
  if (!pathname.endsWith('/') && existsSync(join(path, 'index.html'))) return { status: 301, body: Buffer.from(''), type: 'text/html', location: `${pathname}/${search}` };
  for (const one of [path, join(path, 'index.html')]) {
    try {
      return { status: 200, body: readFileSync(one), type: TYPES[extname(one).toLowerCase()] ?? 'application/octet-stream' };
    } catch {
      // The next one, or none.
    }
  }
  return { status: 404, body: Buffer.from(`Cannot find ${pathname}`), type: 'text/html' };
};
