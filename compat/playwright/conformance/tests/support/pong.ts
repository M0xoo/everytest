import { ping } from './ping';
import * as everything from './ping';

export function pong(left: number): string {
  return left ? `pong ${ping(left - 1)}` : 'end';
}
export const names = () => Object.keys(everything);
