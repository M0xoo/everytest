// Compares what tests left behind. What is the same in all rounds of Playwright has to be the same in EveryTest, to the letter.
// What the app makes up anew each time (ids, codes, keys) is compared by where the same one comes back; times by how far from the start, in steps of 5 minutes.
const MADE_UP = /(hash|secret|publicKey|webauthnUserId)$/;
const IS_TIME = /(At|Date)$/;

const leaves = (value, path = '', found = []) => {
  if (value && typeof value === 'object') {
    const entries = Object.entries(value);
    if (!entries.length) found.push([path, Array.isArray(value) ? '[]' : '{}']);
    for (const [name, one] of entries) leaves(one, path ? `${path}.${name}` : name, found);
  } else found.push([path, value]);
  return found;
};
const timeOf = (path, value) => {
  if (!IS_TIME.test(path) || value === null) return;
  const at = typeof value === 'number' ? value : Date.parse(value);
  return Number.isNaN(at) ? undefined : at;
};
const wordsOf = (path, value) => (typeof value === 'string' && !MADE_UP.test(path) && /[\s/]/.test(value) ? value.split(/([A-Za-z0-9_]+)/) : [value]);
const flat = ({ began, ...left }) => leaves(left).map(([path, value]) => {
  const at = timeOf(path, value);
  return { path, words: at === undefined ? wordsOf(path, value) : [`<${Math.floor((at - began + 5000) / 300_000) * 5} min after the start>`] };
});

/** How records of several rounds look alike, or why they do not. */
export function pattern(rounds) {
  const all = rounds.map(flat);
  const [first, ...others] = all;
  for (const other of others) {
    const at = first.findIndex(({ path, words }, index) => other[index]?.path !== path || (other[index].words.length !== words.length && !MADE_UP.test(path)));
    if (at >= 0 || other.length !== first.length) return { problem: `its own rounds differ at ${(first[at] ?? other[first.length] ?? first[other.length]).path}` };
  }
  const seen = all.map(() => new Map());
  const places = first.map(({ path, words }, index) => ({
    path,
    words: words.map((_, at) => {
      const given = all.map((one) => one[index].words[at]);
      if (given.every((one) => one === given[0])) return { same: given[0] };
      const which = given.map((one, round) => seen[round].get(one) ?? seen[round].set(one, seen[round].size).get(one));
      return { which: which.every((one) => one === which[0]) ? which[0] : null };
    }),
  }));
  return { places };
}

/** The first differences of a record from a pattern. */
export function differences({ places }, record) {
  const given = flat(record);
  const found = [];
  const seen = new Map();
  for (let index = 0; index < Math.max(places.length, given.length) && found.length < 5; index++) {
    const [wanted, got] = [places[index], given[index]];
    if (wanted?.path !== got?.path) {
      found.push(`${wanted?.path ?? 'the end'} was expected, and ${got ? `${got.path} = ${got.words.join('').slice(0, 80)}` : 'the end'} came`);
      break;
    }
    if (wanted.words.length !== got.words.length) {
      found.push(`${got.path}: ${got.words.join('').slice(0, 120)} has other words`);
      continue;
    }
    wanted.words.forEach(({ same, which }, at) => {
      const word = got.words[at];
      if (same !== undefined || which === undefined) {
        if (word !== same) found.push(`${got.path}: ${JSON.stringify(word)?.slice(0, 120)} and not ${JSON.stringify(same)?.slice(0, 120)}`);
        return;
      }
      const mine = seen.get(word) ?? seen.set(word, seen.size).get(word);
      if (which !== null && mine !== which) found.push(`${got.path}: another of the values that the app makes up (number ${mine}, not ${which})`);
    });
  }
  return found;
}

/** How many values were compared to the letter, and how many by where they come back. */
export const counted = ({ places }) => {
  const words = places.flatMap(({ words }) => words);
  return { same: words.filter(({ which }) => which === undefined).length, madeUp: words.filter(({ which }) => which !== undefined).length };
};
