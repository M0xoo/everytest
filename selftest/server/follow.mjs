// Follows a run as a page does, and keeps what came so far. It is in a file of its own as it reads a stream, for which EveryTest needs Node.
export class Follower {
  #said = { text: '', ended: false };

  constructor(run, from, token) {
    this.#read(run, from, { headers: { authorization: `Bearer ${token}` } });
  }

  async #read(run, from, how) {
    for (let isLast = false; ; ) {
      const lines = this.#said.text.split('\n').length - 1;
      const answer = await fetch(`${run}/events?from=${from + lines}`, how);
      const decoder = new TextDecoder();
      for await (const bytes of answer.body) this.#said.text += decoder.decode(bytes, { stream: true });
      if (isLast) break;
      // An answer may end before the run does, and the run before this is asked: then the rest is still to be read.
      const { state } = await (await fetch(run, how)).json();
      isLast = state !== 'running';
      if (isLast) continue;
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    this.#said.ended = true;
  }

  said() {
    return { ...this.#said };
  }
}
