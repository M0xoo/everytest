export interface Shape {
  width: number;
  height: number;
}
export enum Side {
  Left,
  Right,
}
export const area = ({ width, height }: Shape): number => width * height;
