// Starts the installed Chrome, speaks the DevTools protocol with it, and ends all it started.
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const PROGRAM = process.platform === 'linux' ? '/opt/google/chrome/chrome' : '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const FLAGS = [
  '--headless=new', '--remote-debugging-port=0', '--no-first-run', '--no-default-browser-check',
  // Without these, macOS asks the person for their keychain.
  '--use-mock-keychain', '--password-store=basic',
  // Nothing goes out but what a test asks for.
  '--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-default-apps',
  '--disable-extensions', '--disable-domain-reliability', '--disable-breakpad', '--disable-crash-reporter', '--no-pings',
  '--disable-features=Translate,MediaRouter,DialMediaRouteProvider,OptimizationHints',
  // Pages of several tests are all in front.
  '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--disable-background-timer-throttling',
  '--disable-back-forward-cache', '--disable-site-isolation-trials', '--mute-audio', '--hide-scrollbars',
];

export class Chrome {
  #socket; #next = 1; #waiting = new Map(); #listeners = new Map(); #child; #guard; #profile; #exited;

  static async start() {
    const chrome = new Chrome();
    chrome.#profile = mkdtempSync(join(tmpdir(), 'own-browser-'));
    try {
      await chrome.#connect();
    } catch (error) {
      await chrome.stop();
      throw error;
    }
    return chrome;
  }

  async #connect() {
    // `detached` gives it a process group of its own, so that all of it can be ended by our child's id.
    this.#child = spawn(PROGRAM, [...FLAGS, `--user-data-dir=${this.#profile}`, 'about:blank'], { detached: true, stdio: ['ignore', 'ignore', 'pipe'] });
    this.#exited = new Promise(resolve => this.#child.once('exit', resolve).once('error', resolve));
    if (this.#child.pid) {
      // If we are killed, this pipe ends without a word, and the guard cleans up in our place.
      const script = 'read word || { kill -9 -- "-$1"; sleep 1; rm -rf -- "$2"; }';
      this.#guard = spawn('/bin/sh', ['-c', script, 'guard', String(this.#child.pid), this.#profile], { detached: true, stdio: ['pipe', 'ignore', 'ignore'] });
      this.#guard.stdin.on('error', () => {});
    }
    const address = await new Promise((resolve, reject) => {
      let said = '';
      const timer = setTimeout(() => reject(new Error('Chrome did not open its DevTools port within 20 seconds')), 20_000);
      this.#child.once('error', reject);
      this.#child.once('exit', code => reject(new Error(`Chrome ended while it started, with ${code}`)));
      this.#child.stderr.on('data', data => {
        if (said === null) return;
        said += data;
        const found = said.match(/DevTools listening on (ws:\S+)/);
        if (found) { said = null; clearTimeout(timer); resolve(found[1]); }
      });
    });
    this.#socket = new WebSocket(address);
    await new Promise((resolve, reject) => { this.#socket.onopen = resolve; this.#socket.onerror = () => reject(new Error('no connection to Chrome')); });
    this.#socket.onmessage = ({ data }) => this.#receive(JSON.parse(data));
    this.#socket.onclose = () => {
      this.gone = true;
      for (const { reject } of this.#waiting.values()) reject(Object.assign(new Error('Chrome is gone'), { code: 'closed' }));
      this.#waiting.clear();
    };
  }

  #receive(message) {
    if (!message.id) return this.#listeners.get(message.sessionId)?.(message.method, message.params);
    const waiting = this.#waiting.get(message.id);
    this.#waiting.delete(message.id);
    if (message.error) waiting?.reject(new Error(message.error.message));
    else waiting?.resolve(message.result);
  }

  send(method, params = {}, sessionId) {
    if (this.gone) return Promise.reject(Object.assign(new Error('Chrome is gone'), { code: 'closed' }));
    const id = this.#next++;
    return new Promise((resolve, reject) => {
      this.#waiting.set(id, { resolve, reject });
      this.#socket.send(JSON.stringify({ id, method, params, sessionId }));
    });
  }

  listen(sessionId, listener) { this.#listeners.set(sessionId, listener); }
  forget(sessionId) { this.#listeners.delete(sessionId); }

  async stop() {
    if (this.#socket?.readyState === 1) this.send('Browser.close').catch(() => {});
    if (this.#child?.pid) {
      await Promise.race([this.#exited, sleep(this.#socket ? 3000 : 0, null, { ref: false })]);
      // Whatever is left of the group, such as a helper that hangs.
      try { process.kill(-this.#child.pid, 'SIGKILL'); } catch {}
      await this.#exited;
    }
    for (let attempt = 0; attempt < 20; attempt++) {
      try { rmSync(this.#profile, { recursive: true, force: true }); break; } catch { await sleep(50); }
    }
    this.#guard?.stdin.end('done\n');
  }
}
