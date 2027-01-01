// What goes wrong, in the words tests may look for.

class CypressError extends Error {
  constructor(message, more) {
    super(message);
    this.name = 'CypressError';
    Object.assign(this, more);
  }
}

const stop = (message, more) => {
  throw new CypressError(message, more);
};

/** A command that is not there yet. A test never goes on without it. */
const missing = (what) => stop(`EveryTest cannot do ${what} yet.`, { isMissing: true });

const isRegExp = (value) => Object.prototype.toString.call(value) === '[object RegExp]';
const isDefined = (value) => value !== undefined && value !== null;
const isPromise = (value) => isDefined(value) && typeof value.then === 'function' && !(value instanceof Chainer) && value !== cy;

/** An error from anything that can be thrown. */
const toError = (thrown) => {
  if (thrown && typeof thrown === 'object' && 'message' in thrown) return thrown;
  return new Error(typeof thrown === 'string' ? thrown : `An unknown error has occurred: ${thrown}`);
};

/** The error with other words, and all else as it was. */
const reworded = (error, message) => {
  const { message: old, stack = '' } = error;
  try {
    error.message = message;
    if (stack.includes(old)) error.stack = stack.replace(old, () => message);
    else error.stack = `${error.name}: ${message}\n${stack.split('\n').filter((line) => /^\s+at /.test(line)).join('\n')}`;
  } catch {
    // Some errors cannot be changed.
    return Object.assign(new Error(message), { name: error.name, stack });
  }
  return error;
};
