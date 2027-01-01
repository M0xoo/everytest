import { h } from 'vue';

export const Broken = { setup: () => { throw new Error('the component broke'); } };
export const BrokenLater = {
  mounted: () => setTimeout(() => { throw new Error('broke behind the component'); }, 20),
  render: () => h('p', 'fine so far'),
};
