// What the tests of Test262 call, written for tests that run in Rust.
export class Test262Error extends Error {}

const isSame = (a: any, b: any) => (a === b ? a !== 0 || 1 / a === 1 / b : a !== a && b !== b);
const show = (value: any) => (typeof value === 'string' ? JSON.stringify(value) : typeof value === 'number' ? String(value) : typeof value);

export function isTrue(value: any, message?: any) {
  if (value !== true) throw new Error('not true: ' + message);
}
export function sameValue(found: any, wanted: any, message?: any) {
  if (!isSame(found, wanted)) throw new Error(show(found) + ' instead of ' + show(wanted) + ': ' + message);
}
export function notSameValue(found: any, unwanted: any, message?: any) {
  if (isSame(found, unwanted)) throw new Error('still ' + show(found) + ': ' + message);
}
export function compareArray(a: any, b: any) {
  if (a.length !== b.length) return false;
  for (let at = 0; at < a.length; at++) if (!isSame(a[at], b[at])) return false;
  return true;
}
export function sameItems(found: any, wanted: any, message?: any) {
  if (!compareArray(found, wanted)) throw new Error('other items: ' + message);
}
export function throws(kind: any, work: any, message?: any) {
  let failure: any;
  let hasThrown = false;
  try {
    work();
  } catch (error) {
    failure = error;
    hasThrown = true;
  }
  if (!hasThrown) throw new Error('nothing thrown: ' + message);
  if (!(failure instanceof kind)) throw new Error('threw ' + failure + ': ' + message);
}
