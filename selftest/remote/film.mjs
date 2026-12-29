// Tells whether a file is a video that plays.
const HEAD = 0x1a45dfa3;
const SEGMENT = 0x18538067;
const CLUSTER = 0x1f43b675;
const GROUP = 0xa0;
const BLOCKS = [0xa1, 0xa3];

/** The elements of a part of a WebM file, each with its id and what is in it. Fails if one is cut off. */
function* elements(content) {
  for (let at = 0; at < content.length; ) {
    const idLength = Math.clz32(content[at]) - 23;
    const id = content.readUIntBE(at, idLength);
    at += idLength;
    const sizeLength = Math.clz32(content[at]) - 23;
    let size = content[at] & (0xff >> sizeLength);
    for (const byte of content.subarray(at + 1, at + sizeLength)) size = size * 256 + byte;
    at += sizeLength;
    if (at + size > content.length) throw new RangeError('it is cut off');
    yield { id, inside: content.subarray(at, at + size) };
    at += size;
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
  } catch {
    // no such file, or not all of it
  }
  return `a broken video of ${content.length} bytes`;
}
