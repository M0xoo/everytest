// Files that pages download.
import { createReadStream } from 'node:fs';
import { copyFile, mkdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { apiCall, current, strictApi } from './current.mjs';

const REFUSED = 'Pass { acceptDownloads: true } when you are creating your browser context.';

/** Where the browser puts what the pages of this worker download. */
export const DOWNLOADS = join(tmpdir(), `everytest-${process.pid}-downloads`);

export class Download {
  #page;
  #told;
  #file;
  #isAccepted;
  #over = Promise.withResolvers();
  #isOver = false;
  constructor(page, told, isAccepted) {
    if (current.journal) current.journal.cannotRepeat = true;
    this.#page = page;
    this.#told = told;
    this.#file = join(DOWNLOADS, told.id);
    this.#isAccepted = isAccepted;
    this._api = strictApi(this, 'download');
  }
  get _id() {
    return this.#told.id;
  }
  _end(isWhole) {
    this.#isOver = true;
    this.#over.resolve(isWhole);
  }
  _forget() {
    // There is none when the download failed.
    return rm(this.#file, { force: true });
  }
  async #finished(method) {
    if (!this.#isAccepted) throw new Error(`download.${method}: ${REFUSED}`);
    if (!(await this.#over.promise)) throw new Error(`download.${method}: canceled`);
    return this.#file;
  }
  url() {
    return this.#told.url;
  }
  suggestedFilename() {
    return this.#told.name;
  }
  page() {
    return this.#page._api;
  }
  path() {
    return apiCall('download.path()', () => this.#finished('path'));
  }
  saveAs(path) {
    return apiCall(`download.saveAs('${path}')`, async () => {
      const file = await this.#finished('saveAs');
      await mkdir(dirname(path), { recursive: true });
      await copyFile(file, path);
    });
  }
  createReadStream() {
    return apiCall('download.createReadStream()', async () => createReadStream(await this.#finished('createReadStream')));
  }
  async failure() {
    if (!this.#isAccepted) return REFUSED;
    return (await this.#over.promise) ? null : 'canceled';
  }
  async cancel() {
    if (this.#isOver) return;
    await this.#page._ask('cancel_download', { id: this._id });
    await this.#over.promise;
  }
  async delete() {
    await this.#over.promise;
    await this._forget();
  }
}
