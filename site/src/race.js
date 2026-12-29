// What a race says and how it is drawn, for the tools that are shown. The build and the page both use it.
export const LENGTH = 5; // seconds that the slowest tool takes on the screen
const seconds = (value, digits) => `${value.toFixed(digits)} s`;
export const byTime = sides => sides.toSorted((a, b) => a.total - b.total);

/** Which of the shown tools won, or nothing as long as one result leaves that open. */
function winner(sides) {
  const [first] = byTime(sides), rivals = sides.filter(side => !side.us);
  return rivals.length && (first.us ? rivals.every(side => side.settled) : first.settled) ? first : undefined;
}
export function ending(sides, digits) {
  const first = winner(sides), other = first?.us ? byTime(sides)[1] : sides.find(side => side.us);
  if (!first) return 'The same tests, on the same machine.';
  return `${first.name} was done ${sides.length > 2 ? 'first, ' : ''}${seconds(other.total - first.total, digits)} before ${other.name}.`;
}
export function during(sides, now, digits) {
  const done = sides.filter(side => side.total <= now), rest = sides.filter(side => side.total > now);
  if (!winner(sides) || !done.length || !rest.length) return ending(sides, digits);
  const who = (some, end) => `${some.length > 1 ? `${some.length} tools are` : `${some[0].name} is`} ${end}.`;
  return `${who(done, 'done')} ${who(rest, 'still running')}`;
}
export function label(side, sides, digits) {
  const last = byTime(sides).at(-1);
  if (side.total === last.total) return '';
  return sides.length === 2 && winner(sides) ? `done, ${seconds(last.total - side.total, digits)} ahead` : 'done';
}
export function pace(full) {
  const times = full / LENGTH, much = value => value >= 10 ? Math.round(value) : +value.toFixed(1);
  return times >= 1 ? `Played ${much(times)} times faster than it ran.` : `Slowed down, ${much(1 / times)} times slower than it ran.`;
}
export function axis(full) {
  const step = [.25, .5, 1, 5, 10, 30, 60].find(size => full / size <= 8) ?? 120;
  return Array.from({ length: Math.floor(full / step) + 1 }, (_, i) => `<span style="left:${(i * step / full * 100).toFixed(2)}%">${i * step}${i ? '' : ' s'}</span>`).join('');
}
/** What is not on the page because its tool is switched off. */
export function hidden(tools) {
  if (!tools.length) return 'No tool is hidden.';
  const sum = name => tools.reduce((all, tool) => all + tool[name], 0), results = sum('results'), losses = sum('losses');
  return `${tools.length} ${tools.length > 1 ? 'tools are' : 'tool is'} hidden, ${results ? `with ${results} ${results > 1 ? 'results' : 'result'}` : 'without a result'}.${losses ? ` EveryTest is slower in ${losses} of them.` : ''}`;
}
export const absent = names => names.length ? `Not measured yet on these tests: ${names.join(', ')}.` : '';
