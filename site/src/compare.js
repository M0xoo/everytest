import { LENGTH, axis, byTime, during, ending, hidden, label, pace } from './race.js';

const $ = (query, from = document) => from.querySelector(query), $$ = (query, from = document) => [...from.querySelectorAll(query)];
const still = matchMedia('(prefers-reduced-motion: reduce)'), headline = $('#headline'), button = $('#play');
const tools = $$('[data-choose]').map(button => ({ button, id: button.dataset.choose, name: button.dataset.name, results: +button.dataset.results, losses: +button.dataset.losses }));
const usual = tools.filter(tool => tool.results).map(tool => tool.id);
let on, picked = $('[data-pick]').dataset.pick, lanes, sides, digits, app, full, frame;

const say = words => { if (headline.textContent !== words) headline.textContent = words; };
function draw(now) {
  say(during(sides, now, digits));
  for (const { lane, total } of sides) {
    const time = Math.min(now, total);
    let start = 0;
    for (const block of $$('.track i', lane)) {
      const size = +block.style.getPropertyValue('--s');
      block.style.setProperty('--p', Math.max(0, Math.min(1, (time - start) / size))); start += size;
    }
    $('.clock', lane).textContent = `${Math.max(0, time - app).toFixed(digits)} s`;
    if (app) $('.of', lane).textContent = `of ${time.toFixed(digits)} s in total`;
    lane.classList.toggle('over', now >= total);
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
    if (now - from >= LENGTH * 1000) { stop(); return; }
    draw((now - from) / 1000 / LENGTH * full);
    frame = requestAnimationFrame(tick);
  };
  lanes.classList.add('running');
  draw(0);
  frame = requestAnimationFrame(tick);
}
/** Puts the shown tools of the picked race on one scale and starts it. */
function race() {
  if (lanes) stop();
  const picks = $$('[data-pick]').filter(pick => !pick.hidden), pick = picks.find(pick => pick.dataset.pick === picked) ?? picks[0];
  for (const other of $$('[data-pick]')) other.ariaPressed = other === pick;
  for (const panel of $$('.lanes')) panel.hidden = panel.dataset.race !== pick?.dataset.pick;
  $('#nobody').hidden = !!pick; $('#play').hidden = still.matches || !pick;
  if (!pick) { lanes = undefined; say(headline.dataset.open); return; }
  picked = pick.dataset.pick;
  lanes = $('.lanes:not([hidden])'); digits = +lanes.dataset.digits; app = +lanes.dataset.app;
  sides = byTime($$('.lane:not([hidden])', lanes).map(lane => ({ lane, name: lane.dataset.name, total: +lane.dataset.total, us: lane.classList.contains('us'), settled: 'settled' in lane.dataset })));
  full = sides.at(-1).total;
  lanes.style.setProperty('--full', full);
  $('.axis', lanes).innerHTML = axis(full);
  $('.pace', lanes).textContent = pace(full);
  $('h3', lanes).textContent = `${lanes.dataset.title}: ${ending(sides, digits)}`;
  for (const side of sides) {
    const end = $('em', side.lane);
    end.textContent = label(side, sides, digits); end.classList.toggle('in', side.total / full > .6);
    // The headline says it too, so a label that does not fit into its bar is left out.
    end.hidden = false; end.hidden = end.matches('.in') && end.offsetWidth + 32 > (side.total - app) / full * end.parentElement.offsetWidth;
  }
  if (still.matches) stop(); else play();
}
function show() {
  for (const { button, id } of tools) button.ariaPressed = on.has(id);
  for (const part of $$('[data-tool]')) part.hidden = !on.has(part.dataset.tool);
  for (const part of $$('[data-holds]')) part.hidden = !$('[data-tool]:not([hidden])', part);
  for (const pick of $$('[data-pick]')) pick.hidden = !$(`[data-race="${pick.dataset.pick}"] .lane[data-tool]:not([hidden])`);
  $('#hidden').textContent = hidden(tools.filter(tool => !on.has(tool.id)));
  race();
}
/** The tools named in the address. Names nobody knows are left out, and if none is left it is the usual ones. */
function read() {
  const asked = new URLSearchParams(location.search).get('tools');
  const known = tools.map(tool => tool.id).filter(id => asked?.toLowerCase().split(',').includes(id));
  return new Set(asked === '' || known.length ? known : usual);
}
function keep() {
  const address = new URL(location), some = tools.map(tool => tool.id).filter(id => on.has(id));
  address.searchParams.delete('tools');
  if (some.join() !== usual.join()) address.search += `${address.search ? '&' : ''}tools=${some.join()}`;
  history.replaceState(null, '', address);
}

for (const { button, id } of tools) button.onclick = () => { if (!on.delete(id)) on.add(id); keep(); show(); };
for (const pick of $$('[data-pick]')) pick.addEventListener('click', () => { picked = pick.dataset.pick; race(); });
button.onclick = play;
still.addEventListener('change', race);
on = read(); show();
