export enum Size { Small, Large = 'large' }

export namespace Shop {
  export const name: string = 'Corner';
}

export class Shelf {
  constructor(private readonly size: Size, public count = 2) {}

  told = () => `${this.count} ${this.size}`;
}
