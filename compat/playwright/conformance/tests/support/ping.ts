import { pong } from './pong';

export let count = 0;
export const ping = (left: number): string => (left ? `ping ${pong(left - 1)}` : 'end');
export function add() {
  count++;
  return count;
}
export * from './pong';
