// The one section of the front page about Studio, the profiler and teams: a large picture, and a name for each to switch.
import { shows } from './features.mjs';

const VIEWS = [
  {
    feature: 'studio',
    name: 'Studio',
    text: `A Mac app to watch a run, stop where it fails${shows('earlier-runs') ? ', carry on from there, or open an older one.' : ', and carry on from there.'}`,
    picture: 'studio-stopped',
    alt: 'Studio after a failed test: the page of a shop with one button marked, the steps beside it with a button to use its new name, and the time line below',
  },
  {
    feature: 'profiler',
    name: 'Profiler',
    page: 'profile',
    text: 'See where the time of a test run went, and what would make it faster.',
    picture: 'profiler-run',
    alt: 'The profile of a run: what its time went on, the slowest steps, and what to change',
  },
  {
    feature: 'teams',
    name: 'Teams',
    text: 'Every run of your team on your own server, and what to fix first.',
    picture: 'teams-fix',
    alt: 'The first page of a team: the reasons why tests fail, the most important one on top',
  },
];

export function look() {
  const views = VIEWS.filter(({ feature }) => shows(feature));
  if (!views.length) return '';
  const names = views.map(({ feature, name }, at) => `<button aria-pressed="${!at}" data-way="${feature}">${name}</button>`);
  return `<section id="look"><div class="wrap look"><h2>See what your tests do</h2>
${views.length > 1 ? `<div class="ways" role="group" aria-label="Choose what to see">${names.join('')}</div>` : ''}
${views.map(({ feature, name, page = feature, text, picture, alt }, at) => `<div class="view" data-way="${feature}"${at ? ' hidden' : ''}><p>${text} <a href="{{root}}docs/${page}/">${name} guide</a></p>{{shot ${picture} "${alt}"}}</div>`).join('\n')}
</div></section>`;
}
