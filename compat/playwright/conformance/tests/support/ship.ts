import { LogBook } from './log-book';

export class Ship extends LogBook {
  sail(to: string) {
    return this.write(`to ${to}`);
  }
}
