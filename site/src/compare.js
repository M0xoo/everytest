const $ = (query, from = document) => from.querySelector(query), $$ = (query, from = document) => [...from.querySelectorAll(query)];
const LENGTH = 5000; // what the slowest tool takes on the screen, in milliseconds
const still = matchMedia('(prefers-reduced-motion: reduce)'), headline = $('#headline'), button = $('#play');
let lanes, sides, frame;

const text = value => `${value.toFixed(+lanes.dataset.digits)} s`;
const say = words => { if (headline.textContent !== words) headline.textContent = words; };
function draw(seconds) {
  const app = +lanes.dataset.app, [first, last] = sides;
  say('settled' in lanes.dataset && seconds >= first.total && seconds < last.total ? `${first.name} is done. ${last.name} is still running.` : lanes.dataset.end);
  for (const { lane, total } of sides) {
    const time = Math.min(seconds, total);
    let start = 0;
    for (const block of $$('.track i', lane)) {
      const size = +block.style.getPropertyValue('--s');
      block.style.setProperty('--p', Math.max(0, Math.min(1, (time - start) / size))); start += size;
    }
    $('.clock', lane).textContent = text(Math.max(0, time - app));
    if (app) $('.of', lane).textContent = `of ${text(time)} in total`;
    lane.classList.toggle('over', seconds >= total);
  }
}
function stop() {
  cancelAnimationFrame(frame);
  lanes.classList.remove('running');
  draw(Infinity);
}
function play() {
  cancelAnimationFrame(frame);
  let from;
  const tick = now => {
    from ??= now;
    if (now - from >= LENGTH) { stop(); return; }
    draw((now - from) / LENGTH * sides[1].total);
    frame = requestAnimationFrame(tick);
  };
  lanes.classList.add('running');
  draw(0);
  frame = requestAnimationFrame(tick);
}
function choose(id) {
  if (lanes) stop();
  for (const panel of $$('.lanes')) panel.hidden = panel.dataset.race !== id;
  lanes = $('.lanes:not([hidden])');
  sides = $$('.lane', lanes).map(lane => ({ lane, name: $('.who b', lane).textContent, total: +lane.dataset.total })).sort((a, b) => a.total - b.total);
  if (still.matches) stop(); else play();
}

for (const pick of $$('[data-pick]')) pick.addEventListener('click', () => choose(pick.dataset.pick));
button.onclick = play;
const calm = () => { button.hidden = still.matches; if (still.matches) stop(); };
choose($('[data-pick]').dataset.pick);
calm(); still.addEventListener('change', calm);
