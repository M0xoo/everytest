// Runs in Node, which cannot read JSX.
import { randomUUID } from 'node:crypto';

interface CardProps<T> {
  title: string;
  value?: T;
  children?: unknown;
}

export const id = () => randomUUID().length;
export const Card = <T,>({ title }: CardProps<T>) => title;

/** A made-up name for whatever is asked for. */
export const Part = new Proxy({} as Record<string, (props: Record<string, unknown>) => string>, {
  get: (_, name) => Object.assign(() => String(name), { part: String(name) }),
});

export const hello = (
  <Card<number>
    title="Hello &amp; welcome" // to all
    value={1}
  >
    <b>one</b>, two
    {/* nothing */}
    <></>
  </Card>
);

const fragment = (<></> as any).type;
const typeOf = (element: any): string => (element.type === fragment ? 'Fragment' : undefined) ?? element.type?.part ?? element.type?.name ?? String(element.type);
export const outline = (element: any): string => {
  if (typeof element !== 'object') return JSON.stringify(element);
  const { children = [], ...rest } = element.props;
  return `${typeOf(element)}${JSON.stringify(rest)}[${[children].flat().map(outline).join()}]`;
};

/** Expects its answers right away. */
export const numbered = (count: number, name: (at: number) => string) => Array.from({ length: count }, (_, at) => name(at)).join();
export const caught = (work: () => unknown) => {
  try {
    return `answered ${work()}`;
  } catch (error) {
    return `caught ${(error as Error).message}`;
  }
};
/** Only knows the elements it can make itself. */
export const isElement = (value: any) => value.$$typeof === (<i /> as any).$$typeof;
export const later = async (work: () => unknown) => (await work()) as string;

/** Objects to being asked for what it does not have. */
export const strict = () => {
  const names = new Proxy({ a: 1 } as Record<string, number>, {
    get(target, name) {
      if (name in target) return target[name as string];
      throw new Error(`there is no ${String(name)}`);
    },
  });
  return { names, count: 1 };
};
