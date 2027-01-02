import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, watch, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, extname, join } from 'node:path';
import { build } from 'esbuild';
import { Marked } from 'marked';
import { fill as fillFeatures, shows } from './features.mjs';
import { look } from './look.mjs';
import { order } from './order.mjs';
import { compare } from './compare.mjs';

const here = import.meta.dirname, out = process.env.SITE_OUT ?? join(here, 'dist');
const read = file => readFileSync(join(here, file), 'utf8');
const write = (file, text) => { mkdirSync(dirname(join(out, file)), { recursive: true }); writeFileSync(join(out, file), text); };
const escape = text => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const slug = text => text.toLowerCase().replace(/<[^>]+>|&\w+;/g, '').replace(/[^\w]+/g, '-').replace(/^-|-$/g, '');
const GITHUB = 'https://github.com/M0xoo/everytest';
const ADDRESS = 'https://everytest.dev/';

const TOKENS = {
  ts: /(?<dim>\/\/.*)|(?<st>'(?:[^'\\]|\\.)*'|`[^`]*`|(?<=[(\s])\/[^/\s](?:[^/\\]|\\.)*\/\w*)|(?<kw>\b(?:import|from|export|default|const|await|async|return|new|if|for|of)\b)/g,
  py: /(?<dim>#.*)|(?<st>f?"(?:[^"\\]|\\.)*"|f?'(?:[^'\\]|\\.)*')|(?<kw>\b(?:import|def|return|if|for|in|while|not|raise|try|except|as|or)\b)/g,
  go: /(?<dim>\/\/.*)|(?<st>"(?:[^"\\]|\\.)*")|(?<kw>\b(?:package|import|type|struct|var|func|return|if|for|range|switch|case|defer|continue|map)\b)/g,
  rs: /(?<dim>\/\/.*)|(?<st>"(?:[^"\\]|\\.)*")|(?<kw>\b(?:use|struct|impl|for|type|fn|let|mut|async|await|return|if|else|while|match)\b)/g,
  rb: /(?<dim>#(?!\{).*)|(?<st>"(?:[^"\\#]|\\.|#\{(?:"[^"]*"|[^}"])*\})*")|(?<kw>\b(?:require|def|end|while|if|raise|case|when|do|begin|rescue|nil)\b)/g,
  toml: /(?<kw>^\[.*\]$)|(?<st>"[^"]*")/g,
  json: /(?<st>"(?:[^"\\]|\\.)*")/g,
  sh: /(?<dim>^#.*|^\$ )/g,
  prompt: /(?<url>https:\/\/\S+)/g,
  out: /(?<ok>✓|\d+ passed)|(?<bad>✗|\d+ failed)|(?<dim>\(?\b\d[\d.]*m?s\b\)?)/g,
};
TOKENS.js = TOKENS.ts;
/** A line of code wraps where it is too long, two characters further in than it began. */
function lines(code, lang) {
  return code.replace(/\n$/, '').split('\n').map(line => {
    const text = line.trimStart(), rule = TOKENS[lang];
    const plain = s => escape(s).replace(/(?<!github|\.)\.(?=[a-z])/gi, '<wbr>.');
    let html = '', at = 0;
    for (const found of rule ? text.matchAll(rule) : []) {
      const [kind] = Object.entries(found.groups).find(([, value]) => value !== undefined);
      html += plain(text.slice(at, found.index)) + `<span class="${kind}">${escape(found[0])}</span>`;
      at = found.index + found[0].length;
    }
    return `<span class="cl" style="--i:${line.length - text.length}">${html + plain(text.slice(at))}</span>`;
  }).join('');
}
const fold = html => html.replace(/(<pre[^>]*>)([\s\S]*?)(<\/pre>)/g, (_, open, code, close) => code.includes('class="cl"') || !code ? open + code + close
  : open + code.split('\n').map(line => `<span class="cl" style="--i:${line.search(/\S|$/)}">${line.trimStart().replace(/(?<!github|\.)\.(?=[a-z<])/gi, '<wbr>.')}</span>`).join('') + close);

const addresses = new Set();
function page(path, { title, description, body, here: tab, script = '', kind = '' }) {
  const root = '../'.repeat(path.split('/').length - 1) || './';
  const fill = { title: escape(title), description: escape(description), body, script, kind, docs: tab === 'docs' ? 'aria-current="page"' : '', plugins: tab === 'plugins' ? 'aria-current="page"' : '', compare: tab === 'compare' ? 'aria-current="page"' : '', footer: read('src/footer.html') };
  let html = read('src/frame.html');
  for (const name of ['body', ...Object.keys(fill)]) html = html.replaceAll(`{{${name}}}`, () => fill[name]);
  if (!shows('compare')) html = html.replace(/<a href="\{\{root\}\}compare\/"[^>]*>Compare<\/a>/g, '');
  const address = path.replace(/index\.html$/, '');
  addresses.add(ADDRESS + address);
  write(path, html.replaceAll('{{root}}', root).replaceAll('{{github}}', GITHUB).replaceAll('{{address}}', ADDRESS).replaceAll('{{path}}', address));
}

async function make() {
  const catalog = JSON.parse(read('plugins/catalog.json')), groups = JSON.parse(read('docs/order.json')), index = [];

  // Docs
  const pages = groups.flatMap(group => group.pages.map(name => {
    const [, head, text] = read(`docs/${name}.md`).match(/^---\n([\s\S]*?)\n---\n([\s\S]*)$/);
    const meta = Object.fromEntries(head.split('\n').map(line => [line.slice(0, line.indexOf(':')), line.slice(line.indexOf(':') + 1).trim()]));
    return { name, group: group.title, url: name === 'getting-started' ? 'docs/' : `docs/${name}/`, text, ...meta };
  })).filter(doc => !doc.feature || shows(doc.feature));
  pages.forEach((doc, i) => {
    const parts = [];
    const marked = new Marked({ renderer: {
      heading({ tokens, depth }) { const html = this.parser.parseInline(tokens), id = slug(html); if (depth === 2) parts.push({ id, html }); return `<h${depth} id="${id}"><a href="#${id}">${html}</a></h${depth}>\n`; },
      code({ text, lang = '' }) { const [kind, ...name] = lang.split(' '); return `<figure class="code">${name.length ? `<figcaption>${escape(name.join(' '))}</figcaption>` : ''}<pre class="${kind}">${lines(text, kind)}</pre></figure>\n`; },
      blockquote({ tokens }) { return `<aside>${this.parser.parse(tokens)}</aside>\n`; },
      table({ header, rows }) {
        const cells = (row, tag) => `<tr>${row.map(cell => `<${tag}>${this.parser.parseInline(cell.tokens)}</${tag}>`).join('')}</tr>`;
        if (header.length > 2) return `<div class="wide"><table><thead>${cells(header, 'th')}</thead><tbody>${rows.map(row => cells(row, 'td')).join('')}</tbody></table></div>\n`;
        return `<dl class="facts">${rows.map(([a, ...rest]) => `<div><dt>${this.parser.parseInline(a.tokens)}</dt><dd>${rest.map(cell => this.parser.parseInline(cell.tokens)).join(' ')}</dd></div>`).join('')}</dl>\n`;
      },
    } });
    const html = marked.parse(fillFeatures(doc.text)).replace(/href="\//g, 'href="{{root}}')
      .replace(/(?:<section data-tab="[^"]+">[\s\S]*?<\/section>\s*)+/g, group => {
        const names = [...group.matchAll(/data-tab="([^"]+)"/g)].map(found => found[1]);
        return `<div class="tabs"><div class="ways" role="group" aria-label="Language">${names.map((name, i) => `<button aria-pressed="${!i}" data-way="${name}">${name}</button>`).join('')}</div>${group.replace(/data-tab="([^"]+)"/g, (_, name) => `data-way="${name}"${name === names[0] ? '' : ' hidden'}`)}</div>`;
      });
    const side = groups.map(group => `<div><h2>${group.title}</h2><ul>${pages.filter(p => p.group === group.title).map(p => `<li><a href="{{root}}${p.url}"${p === doc ? ' aria-current="page"' : ''}>${p.short ?? p.title}</a></li>`).join('')}</ul></div>`).join('');
    const link = (p, word) => p ? `<a href="{{root}}${p.url}"><span>${word}</span>${p.title}</a>` : '<i></i>';
    page(`${doc.url}index.html`, { title: `${doc.title} · EveryTest docs`, description: doc.description, here: 'docs', kind: 'docs', script: '', body: `
<div class="wrap docs-grid"><nav class="side" aria-label="Docs"><details open><summary>${doc.short ?? doc.title}</summary><div class="groups">${side}</div></details></nav>
<main><article><h1>${doc.title}</h1><p class="lede">${doc.description}</p>${html}</article><nav class="next" aria-label="Other pages">${link(pages[i - 1], 'Before')}${link(pages[i + 1], 'Next')}</nav></main>
<nav class="toc" aria-label="On this page">${parts.length > 1 ? `<h2>On this page</h2><ul>${parts.map(p => `<li><a href="#${p.id}">${p.html}</a></li>`).join('')}</ul>` : ''}</nav></div>` });
    index.push({ title: doc.title, where: doc.group, url: doc.url, text: doc.text.replace(/\{\{shot .*?\}\}/g, '').replace(/[`*#>|[\]]/g, ' ').replace(/\s+/g, ' ') });
    for (const part of parts) index.push({ title: part.html.replace(/<[^>]+>/g, ''), where: doc.title, url: `${doc.url}#${part.id}`, text: '' });
  });

  // Plugins
  // A service has no screen, so it shows what EveryTest has printed about it. `site/shots/services.sh` keeps that.
  const said = p => {
    const [check, ...lines] = read(`plugins/${p.id}.txt`).trimEnd().split('\n'), at = lines.findIndex(line => line.startsWith('Received:'));
    const soft = text => escape(text).replace(/,(?=\S)/g, ',<wbr>').replace(/\)\./g, ')<wbr>.'), row = (line, name) => `<span>${name ? `<i>${name}</i> ` : ''}${soft(line.trim())}</span>`;
    const received = [lines[at].slice(9), ...lines.slice(at + 1)].filter(line => line.trim());
    return { check: `<span><b>✗</b> ${soft(check.replace(/ failed$/, ''))}</span>`, rest: `${row(lines[0].slice(9), 'Expected')}<span><i>Received</i></span><em>${received.map(line => row(line)).join('')}</em>` };
  };
  const shown = p => p.picture ? `<img src="{{root}}plugins/${p.picture}.webp" alt="" width="640" height="440">` : '';
  const card = p => `<a class="card" href="{{root}}plugins/${p.id}/" data-find="${escape([p.name, p.summary, p.fixture, ...p.tags].join(' ').toLowerCase())}">${p.picture ? `<span class="pic">${shown(p)}</span>` : `<pre class="printed" aria-hidden="true">${said(p).rest}</pre>`}<h2>${p.name}</h2><p>${p.summary}</p></a>`;
  page('plugins/index.html', { title: 'Plugins · EveryTest', description: 'What EveryTest can test today, and how to add your own.', here: 'plugins', kind: 'catalog', script: '<script type="module" src="{{root}}catalog.js"></script>', body: read('src/plugins.html').replace('{{cards}}', () => catalog.plugins.map(card).join('')) });
  const KINDS = [['select', 'Find'], ['act', 'Do'], ['expect', 'Check'], ['read', 'Read']];
  for (const p of catalog.plugins) {
    let reference = '';
    if (p.actions) {
      const actions = JSON.parse(read(`plugins/${p.id}.actions.json`)).filter(a => !['view', 'film', 'endFilm'].includes(a.name));
      const rich = s => escape(s).replace(/`([^`]+)`/g, '<code>$1</code>').replace(/\{ (?:[^{}]|\{[^{}]*\})*\}(?![^<]*<\/code>)/g, m => `<code>${m}</code>`);
      reference = `<section class="ref"><h2>Everything it can do</h2>${KINDS.map(([kind, word]) => { const some = actions.filter(a => a.kind === kind); return `<div class="kind"><h3>${word}</h3><dl class="facts">${some.map(a => `<div><dt><code>${kind === 'expect' ? '' : '.'}${a.name}</code></dt><dd>${rich(a.description)}</dd></div>`).join('')}</dl></div>`; }).join('')}</section>`;
    } else reference = `<section class="ref"><h2>Everything it can do</h2>${p.areas.map(([word, items]) => `<div class="kind"><h3>${word}</h3><dl class="facts">${items.map(([a, b]) => `<div><dt><code>${a}</code></dt><dd>${b}</dd></div>`).join('')}</dl></div>`).join('')}</section>`;
    page(`plugins/${p.id}/index.html`, { title: `${p.name} plugin · EveryTest`, description: p.summary, here: 'plugins', kind: 'plugin', body: `<main class="wrap"><a class="back" href="{{root}}plugins/">All plugins</a>
<div class="intro"><div><h1>${p.name}</h1><p class="lede">${p.about}</p><dl class="meta"><div><dt>Fixture</dt><dd><code>${p.fixture}</code></dd></div><div><dt>Program</dt><dd><code>${p.program}</code></dd></div><div><dt>Runs on</dt><dd>${p.needs}</dd></div></dl><a class="btn" href="{{root}}docs/${p.guide}/">Read the guide</a></div>${p.picture ? `<div class="pic">${shown(p)}</div>` : `<pre class="printed">${said(p).check}${said(p).rest}</pre>`}</div>
<section class="use"><h2>A test</h2><figure class="code"><pre class="ts">${lines(p.example.join('\n'), 'ts')}</pre></figure></section>
<section class="use"><h2>Options</h2><div><p>Set them in <code>use</code>, in your config or with <code>test.use()</code>${p.options.under ? `, as <code>${p.options.under}</code>` : ''}.</p><dl class="facts">${p.options.list.map(([a, b]) => `<div><dt><code>${a}</code></dt><dd>${b}</dd></div>`).join('')}</dl></div></section>
${reference}</main><div class="wrap">{{footer}}</div>` });
    index.push({ title: p.name, where: 'Plugins', url: `plugins/${p.id}/`, text: `${p.summary} ${p.about}` });
  }

  if (shows('compare')) {
    const comparison = 'EveryTest against other test tools, on the same tests and the same machine: the times, and where we lose.';
    page('compare/index.html', { title: 'Compare · EveryTest', description: comparison, here: 'compare', kind: 'compare', script: '<link rel="stylesheet" href="{{root}}compare.css"><script type="module" src="{{root}}compare.js"></script>', body: fold(compare(JSON.parse(read('src/compare.json')), JSON.parse(readFileSync(join(here, '../bench/board.json'), 'utf8')), read('src/compare.html'), GITHUB)) });
    index.push({ title: 'Compare', where: 'EveryTest', url: 'compare/', text: `${comparison} Speed, Playwright, Maestro, benchmark.` });
  }

  page('index.html', { title: 'EveryTest: open-source e2e testing for web, mobile and terminal', description: 'Open-source end-to-end testing for web, Android, iPhone, desktop and terminal. Runs Playwright tests too, and shows you and your coding agent why a test failed.', kind: 'home', script: read('src/home.head.html').trim(), body: fold(fillFeatures(read('src/home.html').replace('{{look}}', look).replace('{{order}}', () => order(lines, GITHUB)))) });
  write('search.json', JSON.stringify(index));
  write('sitemap.xml', `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${[...addresses].map(address => `  <url><loc>${address}</loc></url>\n`).join('')}</urlset>\n`);
  cpSync(join(here, 'src/root'), out, { recursive: true });
  for (const file of readdirSync(join(here, 'src')).filter(name => /\.(css|ico|jpg|png|svg)$/.test(name) && (name !== 'compare.css' || shows('compare')))) cpSync(join(here, 'src', file), join(out, file));
  cpSync(join(here, 'src/fonts'), join(out, 'fonts'), { recursive: true });
  for (const file of ['install.ps1', 'install.sh']) cpSync(join(here, '..', file), join(out, file));
  cpSync(join(here, '../container/compose.yml'), join(out, 'compose.yml'));
  for (const file of readdirSync(join(here, 'shots')).filter(name => name.endsWith('.webp'))) cpSync(join(here, 'shots', file), join(out, 'shots', file));
  cpSync(join(here, 'plugins'), join(out, 'plugins'), { recursive: true, filter: file => !/\.(json|txt)$/.test(file) });
  await build({ entryPoints: ['home', 'site', 'catalog', 'picture', ...(shows('compare') ? ['compare'] : [])].map(name => join(here, 'src', `${name}.js`)), outdir: out, bundle: true, minify: true, format: 'esm', splitting: true, logLevel: 'warning' });
  console.log(`${pages.length} docs pages, ${catalog.plugins.length} plugins`);
}
rmSync(out, { recursive: true, force: true });
await make();

if (process.argv.includes('--serve')) {
  const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json', '.jpg': 'image/jpeg', '.webp': 'image/webp', '.woff2': 'font/woff2' };
  let soon;
  for (const folder of ['src', 'docs', 'plugins']) watch(join(here, folder), () => { clearTimeout(soon); soon = setTimeout(() => make().catch(console.error), 80); });
  const port = Number(process.env.PORT ?? 4180);
  createServer((request, response) => {
    let path = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
    if (path.endsWith('/')) path += 'index.html';
    try { const file = join(out, path); if (!file.startsWith(out)) throw 0; const data = readFileSync(file); response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' }).end(data); }
    catch { response.writeHead(404).end('Not found'); }
  }).listen(port, '127.0.0.1', () => console.log(`http://localhost:${port}`));
}
