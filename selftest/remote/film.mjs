// Tells whether a file is a video that plays.
const HEAD = 0x1a45dfa3;
const SEGMENT = 0x18538067;
const CLUSTER = 0x1f43b675;
const GROUP = 0xa0;
const BLOCKS = [0xa1, 0xa3];

/** The number that begins at `at`, whose first byte tells how long it is. A size is without the bit that tells. */
function number(content, at, isSize) {
  const length = [1, 2, 3, 4, 5, 6, 7, 8].find((length) => content[at] >= 0x100 >> length);
  if (!length || at + length > content.length) throw new RangeError('it is cut off');
  const bytes = [...content.subarray(at, at + length)];
  if (isSize) bytes[0] -= 0x100 >> length;
  return { value: bytes.reduce((value, byte) => value * 256 + byte, 0), end: at + length };
}

/** The elements of a part of a WebM file, each with its id and what is in it. Fails if one is cut off. */
function* elements(content) {
  for (let at = 0; at < content.length; ) {
    const id = number(content, at, false);
    const size = number(content, id.end, true);
    at = size.end + size.value;
    if (at > content.length) throw new RangeError('it is cut off');
    yield { id: id.value, inside: content.subarray(size.end, at) };
  }
}

const inside = (content, ...ids) => [...elements(content)].filter(({ id }) => ids.includes(id)).map((element) => element.inside);

/** Every picture of a video, as it was encoded. */
function pictures(content) {
  const [head] = elements(content);
  if (head?.id !== HEAD) return [];
  const clusters = inside(content, SEGMENT).flatMap((segment) => inside(segment, CLUSTER));
  const blocks = clusters.flatMap((cluster) => [cluster, ...inside(cluster, GROUP)]).flatMap((part) => inside(part, ...BLOCKS));
  // before it are the track, the time and flags
  return blocks.map((block) => block.subarray(4));
}

/** What to say of a video. How many pictures it has depends on how long things took. */
export function filmed(content) {
  try {
    const all = pictures(content);
    // the first one builds on no other
    if (all.length && all.every((picture) => picture.length) && !(all[0][0] & 1)) return 'a video';
  } catch (error) {
    if (!(error instanceof RangeError)) throw error;
  }
  return `a broken video of ${content.length} bytes`;
}
