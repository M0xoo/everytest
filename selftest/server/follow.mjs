// Follows a run as a page does, and keeps what came so far. It is in a file of its own as it reads a stream, for which EveryTest needs Node.
export class Follower {
  #said = { text: '', ended: false };

  constructor(url, token) {
    this.#read(url, token);
  }

  async #read(url, token) {
    const answer = await fetch(url, { headers: { authorization: `Bearer ${token}` } });
    const decoder = new TextDecoder();
    for await (const bytes of answer.body) this.#said.text += decoder.decode(bytes, { stream: true });
    this.#said.ended = true;
  }

  said() {
    return { ...this.#said };
  }
}
