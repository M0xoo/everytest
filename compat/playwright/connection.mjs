// The worker's line to the engine: one JSON object per line over a local socket.
import { connect } from 'node:net';

import { current } from './current.mjs';

export class EngineError extends Error {
  constructor({ code, message }) {
    super(message);
    this.name = 'EngineError';
    this.code = code;
  }
}

export class Connection {
  #socket;
  #pending = new Map();
  #next = 1;
  #listeners = new Map();
  onmessage = () => {};

  static open(path) {
    return new Promise((resolve, reject) => {
      const socket = connect(path, () => resolve(new Connection(socket)));
      socket.once('error', reject);
    });
  }

  constructor(socket) {
    this.#socket = socket;
    let rest = '';
    socket.setEncoding('utf8');
    socket.on('data', (chunk) => {
      const lines = (rest + chunk).split('\n');
      rest = lines.pop();
      for (const line of lines) this.#receive(JSON.parse(line));
    });
    // Without the engine there is nobody to report to.
    socket.on('close', () => process.exit(0));
  }

  #receive(message) {
    if (message.reply) {
      const { id, result, error } = message.reply;
      const pending = this.#pending.get(id);
      this.#pending.delete(id);
      current.test?.checkTime();
      if (error) pending?.reject(new EngineError(error));
      else pending?.resolve(result ?? null);
    } else if (message.event) {
      const { plugin, session, event, data } = message.event;
      this.#listeners.get(`${plugin}:${session}`)?.(event, data);
    } else {
      this.onmessage(message);
    }
  }

  send(message) {
    this.#socket.write(`${JSON.stringify(message)}\n`);
  }

  /** Ends it once all that was sent is out. */
  end() {
    return new Promise((done) => this.#socket.end(done));
  }

  /** Whether something sent has not left yet. On Windows, Node keeps it back until its loop turns, which code that never waits prevents. */
  get isBehind() {
    return this.#socket.writableLength > 0;
  }

  /** Waits until everything sent has left. */
  caughtUp() {
    return new Promise((done) => this.#socket.write('', done));
  }

  request(plugin, method, { session, action, params } = {}) {
    return this.#ask((id) => ({ call: { id, plugin, method, session, action, params } }));
  }

  /** Waits for somebody at the terminal. The answer is whether the test goes on by itself. */
  pause(file, line) {
    return this.#ask((id) => ({ pause: { id, file, line } }));
  }

  #ask(message) {
    const id = this.#next++;
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      this.send(message(id));
    });
  }

  listen(plugin, session, listener) {
    this.#listeners.set(`${plugin}:${session}`, listener);
  }

  unlisten(plugin, session) {
    this.#listeners.delete(`${plugin}:${session}`);
  }
}
