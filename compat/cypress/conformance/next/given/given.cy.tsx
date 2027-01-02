import word from 'the-word';
import { Counter } from '../parts/Counter';

it('has the config of Next.js and the given one', () => {
  note('word', word);
  note('given', [typeof __GIVEN__ === 'undefined' ? null : __GIVEN__, __BUILT__]);
  cy.mount(<Counter start={1} />);
  cy.get('output').then(($one) => note('colour', getComputedStyle($one[0]!).color));
});
