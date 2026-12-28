// Puts the test between a page and its web sockets. Each one first asks whether the test takes it.
(() => {
  if (globalThis.__everytestSockets) return;
  const Real = globalThis.WebSocket;
  const sockets = new Map();
  let last = 0;
  const [CONNECTING, OPEN, CLOSING, CLOSED] = [0, 1, 2, 3];

  const encode = (bytes) => {
    let text = '';
    for (const byte of bytes) text += String.fromCharCode(byte);
    return { bytes: btoa(text) };
  };
  const decode = ({ bytes }) => Uint8Array.from(atob(bytes), (character) => character.charCodeAt(0));
  /** What was sent as the test gets it. A blob is read first, so everything goes through the same line. */
  const packed = async (data) => {
    if (typeof data === 'string') return { text: data };
    if (data instanceof Blob) return encode(new Uint8Array(await data.arrayBuffer()));
    if (ArrayBuffer.isView(data)) return encode(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
    if (data instanceof ArrayBuffer) return encode(new Uint8Array(data));
    return { text: String(data) };
  };

  class WebSocket extends EventTarget {
    #id = ++last;
    #real;
    #protocols;
    #isDirect = false;
    #line = Promise.resolve();
    #handlers = {};
    #waiting = [];
    readyState = CONNECTING;
    binaryType = 'blob';
    protocol = '';
    extensions = '';
    bufferedAmount = 0;

    constructor(url, protocols = []) {
      super();
      const address = new URL(url, document.baseURI);
      address.protocol = address.protocol.replace('http', 'ws');
      if (!/^wss?:$/.test(address.protocol)) throw new DOMException(`Failed to construct 'WebSocket': The URL's scheme must be either 'http', 'https', 'ws', or 'wss'. '${address.protocol}' is not allowed.`, 'SyntaxError');
      this.url = address.href;
      this.#protocols = protocols;
      for (const kind of ['open', 'message', 'close', 'error']) {
        this.addEventListener(kind, (event) => this.#handlers[kind]?.call(this, event));
      }
      sockets.set(this.#id, {
        direct: () => {
          this.#isDirect = true;
          this.#connect();
        },
        connect: () => this.#connect(),
        open: () => this.#open([protocols].flat()[0] ?? ''),
        toPage: (data) => this.#receive(data),
        toServer: (data) => this.#pass(data),
        closePage: (code, reason) => this.#end(code, reason, true),
        closeServer: (code, reason) => {
          if (this.#real) this.#real.close(...(code >= 3000 || code === 1000 ? [code, reason] : []));
          else this.#tell('server closed', { code, reason });
        },
      });
      this.#tell('new', { url: this.url, protocols: [protocols].flat() });
    }

    #tell(kind, more) {
      this.#line = this.#line.then(async () => {
        const { data, ...rest } = more;
        void globalThis.__everytest_socket({ kind, id: this.#id, ...rest, ...(data === undefined ? {} : await packed(data)) });
      });
    }

    #connect() {
      if (this.#real) return;
      this.#real = new Real(this.url, this.#protocols);
      this.#real.binaryType = 'arraybuffer';
      this.#real.onopen = () => {
        this.extensions = this.#real.extensions;
        for (const data of this.#waiting) this.#real.send(data);
        this.#waiting = [];
        this.#open(this.#real.protocol);
      };
      this.#real.onmessage = ({ data }) => {
        if (this.#isDirect) this.#receive(typeof data === 'string' ? { text: data } : encode(new Uint8Array(data)));
        else this.#tell('from server', { data });
      };
      this.#real.onerror = () => this.dispatchEvent(new Event('error'));
      this.#real.onclose = ({ code, reason, wasClean }) => {
        if (this.#isDirect) this.#end(code, reason, wasClean);
        else this.#tell('server closed', { code, reason });
      };
    }

    #pass(data) {
      const content = data.text ?? decode(data);
      if (this.#real?.readyState === CONNECTING) this.#waiting.push(content);
      else this.#real?.send(content);
    }

    #open(protocol) {
      if (this.readyState !== CONNECTING) return;
      this.readyState = OPEN;
      this.protocol = protocol;
      this.dispatchEvent(new Event('open'));
    }

    #receive(data) {
      this.#open([this.#protocols].flat()[0] ?? '');
      if (this.readyState !== OPEN) return;
      let content = data.text;
      if (content === undefined) {
        const bytes = decode(data);
        content = this.binaryType === 'blob' ? new Blob([bytes]) : bytes.buffer;
      }
      this.dispatchEvent(new MessageEvent('message', { data: content, origin: new URL(this.url).origin }));
    }

    #end(code = 1005, reason = '', wasClean = true) {
      if (this.readyState === CLOSED) return;
      this.readyState = CLOSED;
      sockets.delete(this.#id);
      this.dispatchEvent(new CloseEvent('close', { code, reason, wasClean }));
    }

    send(data) {
      if (this.readyState === CONNECTING) throw new DOMException("Failed to execute 'send' on 'WebSocket': Still in CONNECTING state.", 'InvalidStateError');
      if (this.readyState !== OPEN) return;
      if (this.#isDirect) this.#real.send(data);
      else this.#tell('from page', { data });
    }

    close(code, reason) {
      if (code !== undefined && code !== 1000 && !(code >= 3000 && code <= 4999)) {
        throw new DOMException(`Failed to execute 'close' on 'WebSocket': The close code must be either 1000, or between 3000 and 4999. ${code} is neither.`, 'InvalidAccessError');
      }
      if (this.readyState >= CLOSING) return;
      this.readyState = CLOSING;
      if (this.#isDirect) this.#real.close(...(code === undefined ? [] : [code, reason]));
      else this.#tell('page closed', { code, reason });
    }

    static {
      for (const kind of ['open', 'message', 'close', 'error']) {
        Object.defineProperty(this.prototype, `on${kind}`, {
          get() {
            return this.#handlers[kind] ?? null;
          },
          set(handler) {
            this.#handlers[kind] = typeof handler === 'function' ? handler : undefined;
          },
          enumerable: true,
          configurable: true,
        });
      }
      for (const [name, value] of Object.entries({ CONNECTING, OPEN, CLOSING, CLOSED })) {
        Object.defineProperty(this, name, { value, enumerable: true });
        Object.defineProperty(this.prototype, name, { value, enumerable: true });
      }
    }
  }

  globalThis.WebSocket = WebSocket;
  Object.defineProperty(globalThis, '__everytestSockets', { value: sockets });
})();
