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

/** Keeps what is between {{if feature}} and {{end}} if the feature is shown, {{if !feature}} if it is not, and puts in the pictures. */
export function fill(html) {
  return html
    .replace(/\{\{if (!?)([\w-]+)\}\}([^]*?)\{\{end\}\}/g, (_, not, name, inner) => (shows(name) === !not ? inner : ''))
    .replace(/\{\{shot ([\w-]+) "([^"]+)"\}\}/g, (_, name, alt) => ['light', 'dark'].map((theme) => shot(name, theme, alt)).join(''));
}

function shot(name, theme, alt) {
  const missing = Object.keys(SIZES).map((size) => `shots/${name}${size}-${theme}.webp`).find((file) => !existsSync(join(here, file)));
  if (missing) {
    if (!asked.length) throw new Error(`${missing} is not there, and what is shown needs it`);
    return `<span class="shot missing on-${theme}">${name}, ${theme}: ${alt}</span>`;
  }
  const at = (size) => `{{root}}shots/${name}${size}-${theme}.webp`;
  const [width, height] = SIZES[''], [narrow, tall] = SIZES['-phone'];
  return `<picture class="shot on-${theme}"><source media="(max-width:860px)" srcset="${at('-phone')}" width="${narrow}" height="${tall}"><img src="${at('')}" width="${width}" height="${height}" loading="lazy" alt="${alt}"></picture>`;
}
