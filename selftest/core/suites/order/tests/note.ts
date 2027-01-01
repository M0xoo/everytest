import { appendFileSync } from 'node:fs';

export const note = (text: string) => appendFileSync(`${process.env.PLACES}/order`, `${text}\n`);
