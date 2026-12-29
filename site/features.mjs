// What the site says of features that come one by one. One that is `false` in src/features.json leaves no trace on it.
// SITE_SHOW=studio,teams shows some anyway, with an empty frame for each picture that is not there yet.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const here = import.meta.dirname;
const features = JSON.parse(readFileSync(join(here, 'src/features.json'), 'utf8'));
const asked = (process.env.SITE_SHOW ?? '').split(',').filter(Boolean);
for (const name of asked) if (!(name in features)) throw new Error(`SITE_SHOW: there is no feature ${name}`);
const SIZES = { '': [2560, 1600], '-phone': [780, 1400] };

export function shows(name) {
  if (!(name in features)) throw new Error(`features.json does not name ${name}`);
  return features[name] || asked.includes(name);
}

/** Leaves out what is between {{if feature}} and {{end}} while the feature is not shown, and puts in its pictures. */
export function fill(html) {
  return html
    .replace(/\{\{if ([\w-]+)\}\}([^]*?)\{\{end\}\}/g, (_, name, inner) => (shows(name) ? inner : ''))
    .replace(/\{\{shot ([\w-]+) "([^"]+)"\}\}/g, (_, name, alt) => ['light', 'dark'].map((theme) => shot(name, theme, alt)).join(''));
}

function shot(name, theme, alt) {
  const there = (size) => existsSync(join(here, 'shots', `${name}${size}-${theme}.webp`));
  if (!there('')) {
    if (!asked.length) throw new Error(`shots/${name}-${theme}.webp is not there, and a section that is shown needs it`);
    return `<span class="shot missing on-${theme}">${name}, ${theme}: ${alt}</span>`;
  }
  const at = (size) => `{{root}}shots/${name}${size}-${theme}.webp`;
  const [width, height] = SIZES[''], [narrow, tall] = SIZES['-phone'];
  const phone = there('-phone') ? `<source media="(max-width:860px)" srcset="${at('-phone')}" width="${narrow}" height="${tall}">` : '';
  return `<picture class="shot on-${theme}">${phone}<img src="${at('')}" width="${width}" height="${height}" loading="lazy" alt="${alt}"></picture>`;
}
