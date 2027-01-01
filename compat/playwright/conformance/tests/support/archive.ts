// A library can export far more than a test imports, such as the words of every language. It uses what only Node has.
import { createHash } from 'node:crypto';

let looks = 0;

export const archive = {
  get pages() {
    looks++;
    return ['one', 'two'];
  },
};
export const timesRead = () => looks;
export const shelfOf = (title: string) => createHash('sha256').update(title).digest('hex').slice(0, 2);
export const textIn = async (file: { arrayBuffer(): Promise<ArrayBuffer> }) => {
  const memory = await file.arrayBuffer();
  return `${memory.constructor.name} ${Buffer.from(memory)}`;
};
