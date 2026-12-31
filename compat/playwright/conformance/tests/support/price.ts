import { runInThisContext } from 'node:vm';

// Lives in Node, and stands for a number as the decimals of a database do.
export const price = runInThisContext(`new (class Price { valueOf() { return '5.5'; } toString() { return '5.5'; } })()`);
