// Adds up what the time of a test went on.
export type Phase = { kind: string; at: number; ms: number; detail?: string };
type Step = { title: string; phases?: Phase[]; steps: Step[]; location?: { file: string; line: number } };
export type Ran = { title: string; duration: number; phases?: Phase[]; steps: Step[]; worker: number; began: number };

/** The phases of a test and of all its steps. */
export function phasesOf(of: { phases?: Phase[]; steps: Step[] }): Phase[] {
  return [...(of.phases ?? []), ...of.steps.flatMap(phasesOf)];
}

/** Milliseconds by kind. Of phases that overlap, the one that began later counts, and the shorter one if they began together. */
export function spent(ran: Ran): Record<string, number> {
  const phases = phasesOf(ran);
  const inside = (time: number) => Math.min(Math.max(time, 0), ran.duration);
  const times = [0, ran.duration, ...phases.flatMap(({ at, ms }) => [inside(at), inside(at + ms)])];
  const edges = [...new Set(times)].sort((a, b) => a - b);
  const sums: Record<string, number> = {};
  for (let i = 1; i < edges.length; i++) {
    const [from, to] = [edges[i - 1], edges[i]];
    const there = phases.filter(({ at, ms }) => at <= from && at + ms >= to);
    const [first] = there.sort((a, b) => b.at - a.at || a.ms - b.ms);
    const kind = first?.kind ?? 'unexplained';
    sums[kind] = (sums[kind] ?? 0) + to - from;
  }
  return sums;
}
