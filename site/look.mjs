// The one section of the front page about Studio, the profiler and teams: a large picture, a name for each to switch, and the heading to it.
import { shows } from './features.mjs';

const FAILED = `<h2>It failed. <br>Here is why.</h2><p>EveryTest stops at the step and shows what was there instead. Fix it, and <a href="{{root}}docs/carry-on/">carry on from that step</a>.</p>`;
const VIEWS = [
  {
    feature: 'studio',
    name: 'Studio',
    text: `A Mac app that comes with the release. Watch a run, stop where it fails${shows('earlier-runs') ? ', carry on from there, or open an older one.' : ', and carry on from there.'}`,
    picture: 'studio-stopped',
    alt: 'Studio after a failed test: the page of a shop with one button marked, the steps beside it with a button to use its new name, and the time line below',
  },
  {
    feature: 'profiler',
    name: 'Profiler',
    page: 'profile',
    head: '<h2>It was slow. <br>Here is why.</h2><p>Every run keeps what its time went on. Ask for it afterwards: nothing runs again.</p>',
    text: 'See where the time of a test run went, and what would make it faster.',
    picture: 'profiler-run',
    alt: 'The profile of a run: whose time it was, what would make it faster, and the five things that took the longest',
  },
  {
    feature: 'teams',
    name: 'Teams',
    text: 'Every run of your team on your own server, and the screen where a test failed.',
    picture: 'teams-run',
    alt: 'A run on the server of a team: three tests that failed for the same reason, the page of a shop where the first one stopped, and its steps',
  },
];

export function look() {
  const views = VIEWS.filter(({ feature }) => shows(feature));
  if (!views.length) return `<div class="head">${FAILED}</div>`;
  const heads = Map.groupBy(views, ({ head = FAILED }) => head);
  const names = views.map(({ feature, name }, at) => `<button aria-pressed="${!at}" data-way="${feature}">${name}</button>`);
  return `<div class="look" id="look">${[...heads].map(([head, of], at) => `<div class="head" data-way="${of.map(({ feature }) => feature).join(' ')}"${at ? ' hidden' : ''}>${head}</div>`).join('')}
${views.length > 1 ? `<div class="ways" role="group" aria-label="Choose what to see">${names.join('')}</div>` : ''}
${views.map(({ feature, name, page = feature, text, picture, alt }, at) => `<div class="view" data-way="${feature}"${at ? ' hidden' : ''}>{{shot ${picture} "${alt}"}}<p>${text} <a href="{{root}}docs/${page}/">${name} guide</a></p></div>`).join('\n')}
</div>`;
}
