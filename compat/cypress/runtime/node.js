// Commands that need Node: tasks, files, programs and pictures.

const { Buffer } = bufferLibrary;
const bytesOf = (base64) => Buffer.from(base64, 'base64');
/** What the worker read: bytes, or a value. */
const received = ({ bytes, value }) => (bytes === undefined ? value : bytesOf(bytes));

parent('task', async function (name, given, options = {}) {
  this.limit = Infinity;
  if (typeof name !== 'string' || !name) stop(`\`cy.task()\` must be passed a non-empty string as its 1st argument. You passed: \`${name ?? ''}\`.`);
  const timeout = options.timeout ?? setting('taskTimeout');
  const { value, problem, isLate } = await call('task', { name, given, isGiven: given !== undefined, timeout });
  if (isLate) stop(`\`cy.task('${name}')\` timed out after waiting \`${timeout}ms\`.`);
  if (problem !== undefined) stop(`\`cy.task('${name}')\` failed with the following error:\n\n${problem}`);
  this.keeps = value;
});

parent('exec', async function (program, options = {}) {
  this.limit = Infinity;
  if (typeof program !== 'string' || !program) stop('`cy.exec()` must be passed a non-empty string as its 1st argument. You passed: `' + (program ?? '') + '`.');
  const { failOnNonZeroExit = true, env, timeout = setting('execTimeout') ?? 60000 } = options;
  const { stdout, stderr, exitCode, isLate } = await call('exec', { program, env, timeout });
  if (isLate) stop(`\`cy.exec('${program}')\` timed out after waiting \`${timeout}ms\`.`);
  if (exitCode && failOnNonZeroExit) {
    const said = [['Stdout', stdout], ['Stderr', stderr]].filter(([, text]) => text).map(([word, text]) => `\n\n${word}:\n${text.slice(0, 200)}`).join('');
    stop(`\`cy.exec('${program}')\` failed because the command exited with a non-zero code.\n\nPass \`{failOnNonZeroExit: false}\` to ignore exit code failures.\n\nInformation about the failure:\nCode: ${exitCode}${said}`);
  }
  this.keeps = { stdout, stderr, [isVersion(15) ? 'exitCode' : 'code']: exitCode };
});

const encodingAnd = (encoding, options) => (encoding && typeof encoding === 'object' && !isRegExp(encoding) ? [encoding.encoding, encoding] : [encoding, options ?? {}]);

parent('readFile', async function (path, ...rest) {
  this.limit = Infinity;
  const [encoding, options] = encodingAnd(...rest);
  if (typeof path !== 'string' || !path) stop('`cy.readFile()` must be passed a non-empty string as its 1st argument. You passed: `' + (path ?? '') + '`.');
  await refetch(this, async (mayBeNothing) => {
    const read = await call('readFile', { path, encoding, isGiven: encoding !== undefined });
    tellLater(this, { path: read.path });
    if (!read.isMissing) {
      if (read.problem) stop(`\`cy.readFile("${path}")\` failed while trying to read the file at the following path:\n\n\`${read.path}\`\n\nThe following error occurred:\n\n  > "${read.problem}"`);
      return received(read);
    }
    if (mayBeNothing) return null;
    return stop(`\`cy.readFile("${path}")\` failed because the file does not exist at the following path:\n\n\`${read.path}\``, { name: 'AssertionError' });
  }, options.timeout ?? setting('defaultCommandTimeout'));
});

parent('writeFile', async function (path, contents, ...rest) {
  this.limit = Infinity;
  const [encoding = 'utf8', options] = encodingAnd(...rest);
  if (typeof path !== 'string' || !path) stop('`cy.writeFile()` must be passed a non-empty string as its 1st argument. You passed: `' + (path ?? '') + '`.');
  const isWritable = typeof contents === 'string' || (contents && typeof contents === 'object');
  if (!isWritable) stop(`\`cy.writeFile()\` must be passed a non-empty string, an object, or an array as its 2nd argument. You passed: \`${contents}\`.`);
  const what = isBytes(contents) ? { bytes: Buffer.from(contents).toString('base64') } : { text: typeof contents === 'string' ? contents : JSON.stringify(contents, null, 2) };
  const { problem, path: whole } = await call('writeFile', { path, encoding, flag: options.flag ?? 'w', ...what });
  tellLater(this, { path: whole });
  if (problem) stop(`\`cy.writeFile("${path}")\` failed while trying to write the file at the following path:\n\n\`${whole}\`\n\nThe following error occurred:\n\n  > "${problem}"`);
  this.keeps = null;
});

/** Each asks for its own copy, as tests change what they get. */
const fixtures = new Map();
const loadFixture = async (path, encoding) => {
  // Up to 13 a file stays as it was read first.
  const key = isVersion(14) ? `${encoding} ${path}` : path;
  if (!fixtures.has(key)) fixtures.set(key, call('fixture', { path, encoding, isGiven: encoding !== undefined }));
  const read = await fixtures.get(key);
  if (read.isMissing) {
    fixtures.delete(key);
    const kinds = isVersion(16) ? '.json, .js, .html, .txt, .csv, .png, .jpg, .jpeg, .gif, .tif, .tiff, .zip' : '.json, .js, .coffee, .html, .txt, .csv, .png, .jpg, .jpeg, .gif, .tif, .tiff, .zip';
    throw Object.assign(new Error(`A fixture file could not be found at any of the following paths:\n\n    > ${read.shown}\n    > ${read.shown}.[ext]\n\nCypress looked for these file extensions at the provided path:\n\n    > ${kinds}\n\nProvide a path to an existing fixture file.`), { isFinal: true });
  }
  if (read.problem) throw Object.assign(new Error(read.problem), { isFinal: true });
  const value = received(read);
  return value && typeof value === 'object' && !isBytes(value) ? structuredClone(value) : value;
};
parent('fixture', async function (path, encoding, options) {
  if (config.values.fixturesFolder === false) stop('`cy.fixture()` is not valid because you have configured `fixturesFolder` to `false`.');
  if (typeof path !== 'string') stop('`cy.fixture()` must be passed a string as its 1st argument.');
  [encoding, options] = encodingAnd(encoding, options);
  this.set('timeout', options.timeout ?? setting('responseTimeout'));
  this.fileName = path.split('/').at(-1);
  this.keeps = await loadFixture(path, encoding);
});

const inBytes = (size) => (size < 1024 ? `${size} B` : size < 1024 ** 2 ? `${Number((size / 1024).toFixed(2))} KB` : `${Number((size / 1024 ** 2).toFixed(2))} MB`);
const pictureDefaults = { scale: false, disableTimersAndAnimations: true, screenshotOnRunFailure: true, blackout: [], overwrite: false, onBeforeScreenshot() {}, onAfterScreenshot() {}, capture: 'fullPage' };
let pictures = 0;
action('screenshot', async function (subject, name, options) {
  this.limit = Infinity;
  if (name && typeof name === 'object') [name, options] = [undefined, name];
  const all = { ...pictureDefaults, ...options };
  const element = isElements(subject) ? $(subject)[0] : null;
  if (isElements(subject) && $(subject).length > 1) stop(`\`cy.screenshot()\` only works for a single element. You attempted to screenshot ${$(subject).length} elements.`);
  const $shown = $(element ?? page.document.documentElement);
  all.onBeforeScreenshot($shown);
  const covers = [];
  for (const one of $(page.document).find([all.blackout].flat().join(', ') || null).toArray()) {
    const { left, top, width, height } = one.getBoundingClientRect();
    const cover = page.document.createElement('div');
    cover.style.cssText = `position:absolute;left:${left + page.window.scrollX}px;top:${top + page.window.scrollY}px;width:${width}px;height:${height}px;background:black;z-index:2147483647`;
    page.document.body.append(cover);
    covers.push(cover);
  }
  if (element) element.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  const rect = element?.getBoundingClientRect();
  const { clip } = all;
  const { scrollWidth, scrollHeight } = page.document.documentElement;
  const isWhole = !element && all.capture === 'fullPage';
  const [width, height] = size;
  if (isWhole) Object.assign(page.frame.style, { width: `${Math.max(width, scrollWidth)}px`, height: `${Math.max(height, scrollHeight)}px` });
  try {
    const padding = [all.padding ?? 0].flat();
    const [up, right = up, down = up, left = right] = padding;
    const area = rect ? { x: rect.left - left, y: rect.top - up, width: rect.width + left + right, height: rect.height + up + down } : { x: 0, y: 0, width: isWhole ? Math.max(width, scrollWidth) : width, height: isWhole ? Math.max(height, scrollHeight) : height };
    const cut = clip ? { x: area.x + clip.x, y: area.y + clip.y, width: clip.width, height: clip.height } : area;
    const details = await call('screenshot', { name: name ?? null, titles: state.test.titlePath(), clip: cut, blackout: [all.blackout].flat(), overwrite: all.overwrite, attempt: state.test.attempt ?? 0, count: ++pictures });
    tellLater(this, { picture: { ...lodash.omit(details, ['blackout']), blackout: [all.blackout].flat(), capture: all.capture, disableTimersAndAnimations: all.disableTimersAndAnimations, overwrite: all.overwrite, dimensions: `${details.dimensions.width}px x ${details.dimensions.height}px`, size: inBytes(details.size), duration: `${details.duration}ms` } });
    all.onAfterScreenshot($shown, details);
    tell('after:screenshot', $shown, details);
  } finally {
    covers.forEach((cover) => cover.remove());
    if (isWhole) Object.assign(page.frame.style, { width: `${width}px`, height: `${height}px` });
  }
  this.keepsChain = true;
}, { subject: 'optional' });
