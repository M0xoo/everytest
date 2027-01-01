// One page of a session: what a test can do with it, over the DevTools protocol.
import { setTimeout as sleep } from 'node:timers/promises';
import { engine } from './engine.mjs';
import { keyFor, MODIFIERS } from './keys.mjs';

const ENGINE = `(${engine})()`;
const LIFE = { commit: 'commit', domcontentloaded: 'DOMContentLoaded', load: 'load', networkidle: 'networkIdle' };
const PLAIN = 'plain:';
const held = object => (object.startsWith(PLAIN) ? JSON.parse(object.slice(PLAIN.length)) : { objectId: object });
const BITS = { left: 1, right: 2, middle: 4 };
export const fail = (code, message) => Object.assign(new Error(message), { code });
const unsupported = message => fail('unsupported', `${message} is not in this browser`);
/// The page went on to another document while we asked, so the same can be asked there.
const moved = error => /context|Cannot find|Not attached to an active page|Inspected target navigated|No frame|not been found/i.test(error.message) && !error.code;

/// Refuses what a test asked for and would not get, instead of leaving it out in silence.
function only(params, ...known) {
  for (const [name, value] of Object.entries(params)) {
    if (['page', 'timeout', ...known].includes(name) || value === null || value === false || (Array.isArray(value) && !value.length)) continue;
    throw unsupported(`the option '${name}'`);
  }
}

export class Page {
  #chrome; #id; #main; #world; #frame; #loader; #loads = new Map(); #stirred = false;
  #x = 0; #y = 0; #buttons = 0; #held = 0;

  static async open(chrome, context, settings, tell) {
    const page = new Page();
    page.#chrome = chrome;
    const { targetId } = await chrome.send('Target.createTarget', { url: 'about:blank', browserContextId: context });
    page.target = targetId;
    const { sessionId } = await chrome.send('Target.attachToTarget', { targetId, flatten: true });
    page.#id = sessionId;
    page.#frame = targetId;
    chrome.listen(sessionId, (method, params) => page.#hear(method, params, tell));
    await Promise.all([
      page.#send('Page.enable'), page.#send('Runtime.enable'), page.#send('Page.setLifecycleEventsEnabled', { enabled: true }),
      page.#send('Emulation.setFocusEmulationEnabled', { enabled: true }), ...page.#settle(settings),
    ]);
    return page;
  }

  #send(method, params) { return this.#chrome.send(method, params, this.#id); }

  #settle(given) {
    const all = [], { viewport, screen, media } = given;
    const known = ['viewport', 'screen', 'deviceScaleFactor', 'isMobile', 'hasTouch', 'userAgent', 'locale', 'timezoneId', 'media', 'bypassCSP', 'ignoreHTTPSErrors', 'javaScriptDisabled', 'offline', 'serviceWorkers', 'followsRequests'];
    for (const [name, value] of Object.entries(given)) if (!known.includes(name) && value !== null && value !== false) throw unsupported(`the setting '${name}'`);
    this.metrics = { deviceScaleFactor: given.deviceScaleFactor ?? 1, mobile: !!given.isMobile, screenWidth: screen?.width, screenHeight: screen?.height };
    if (viewport) all.push(this.set_viewport(viewport));
    if (given.hasTouch) all.push(this.#send('Emulation.setTouchEmulationEnabled', { enabled: true }));
    if (given.locale) all.push(this.#send('Emulation.setLocaleOverride', { locale: given.locale }));
    if (given.locale || given.userAgent) all.push(this.#send('Emulation.setUserAgentOverride', { userAgent: given.userAgent ?? this.#chrome.agent, acceptLanguage: given.locale }));
    if (given.timezoneId) all.push(this.#send('Emulation.setTimezoneOverride', { timezoneId: given.timezoneId }));
    if (media) all.push(this.#send('Emulation.setEmulatedMedia', { media: media.type ?? '', features: Object.entries(media.features ?? {}).map(([name, value]) => ({ name, value })) }));
    if (given.bypassCSP) all.push(this.#send('Page.setBypassCSP', { enabled: true }));
    if (given.ignoreHTTPSErrors) all.push(this.#send('Security.setIgnoreCertificateErrors', { ignore: true }));
    if (given.javaScriptDisabled) all.push(this.#send('Emulation.setScriptExecutionDisabled', { value: true }));
    if (given.offline) all.push(this.#send('Network.emulateNetworkConditions', { offline: true, latency: 0, downloadThroughput: -1, uploadThroughput: -1 }));
    if (given.serviceWorkers === 'block') all.push(this.#send('Network.enable').then(() => this.#send('Network.setBypassServiceWorker', { bypass: true })));
    return all;
  }

  #hear(method, params, tell) {
    const main = params.frameId === this.#frame || params.frame?.id === this.#frame;
    if (method === 'Runtime.executionContextCreated') {
      const { id, auxData } = params.context;
      if (auxData?.isDefault && auxData.frameId === this.#frame) this.#main = id;
    } else if (method === 'Runtime.executionContextDestroyed') {
      if (params.executionContextId === this.#main) this.#main = undefined;
      if (params.executionContextId === this.#world) this.#world = undefined;
    } else if (method === 'Runtime.executionContextsCleared') {
      this.#main = this.#world = undefined;
    } else if (method === 'Page.lifecycleEvent' && main) {
      if (!this.#loads.has(params.loaderId)) this.#loads.set(params.loaderId, new Set());
      this.#loads.get(params.loaderId).add(params.name);
    } else if (method === 'Page.frameNavigated' && main) {
      this.#loader = params.frame.loaderId;
      this.#stirred = false;
      this.#world = undefined;
      for (const loader of this.#loads.keys()) if (loader !== this.#loader) this.#loads.delete(loader);
      tell(params.frame.unreachableUrl ?? params.frame.url + (params.frame.urlFragment ?? ''));
    } else if (method === 'Page.navigatedWithinDocument' && main) tell(params.url);
    else if ((method === 'Page.frameRequestedNavigation' && main && params.disposition === 'currentTab') || (method === 'Page.frameStartedNavigating' && main && !/sameDocument/i.test(params.navigationType))) this.#stirred = true;
    else if (method === 'Page.frameStoppedLoading' && main) this.#stirred = false;
    else if (method === 'Page.javascriptDialogOpening') {
      // No test can answer it here, and the page would stand still: leave it, as somebody who cancels.
      this.#send('Page.handleJavaScriptDialog', { accept: params.type === 'beforeunload' }).catch(() => {});
    } else if (method === 'Inspector.targetCrashed') this.crashed = true;
  }

  // ---- Running things in the page

  async #call(functionDeclaration, args, where) {
    const answer = await this.#send('Runtime.callFunctionOn', { functionDeclaration, arguments: args, returnByValue: true, ...where });
    if (answer.exceptionDetails) {
      const { exception, text } = answer.exceptionDetails;
      const said = exception?.description?.split('\n    at ')[0] ?? (exception && 'value' in exception ? String(exception.value) : text);
      throw fail('invalid', said.split('\n')[0]);
    }
    return answer.result;
  }

  async #own() {
    if (this.#world) return this.#world;
    const { executionContextId } = await this.#send('Page.createIsolatedWorld', { frameId: this.#frame, worldName: 'own-browser' });
    await this.#send('Runtime.evaluate', { expression: ENGINE, contextId: executionContextId });
    return (this.#world = executionContextId);
  }

  async #ask(name, given = {}) {
    if (this.crashed) throw fail('closed', 'the page crashed');
    const executionContextId = await this.#own();
    const { value } = await this.#call('function (name, given) { return ownBrowser(name, given); }', [{ value: name }, { value: given }], { executionContextId });
    if (value?.invalid) throw fail('invalid', value.invalid);
    if (value?.unknown) throw unsupported(given.matcher ?? given.property ?? given.state);
    return value;
  }

  /// Asks until `done` says that the answer will do, and notes what it waited for.
  async #until(timeout, phases, ask, done, late) {
    const end = performance.now() + timeout;
    let value, waited;
    for (let pause = 5; ; pause = Math.min(pause * 2, 50)) {
      try {
        value = await ask();
        if (done(value)) break;
      } catch (error) {
        if (!moved(error)) throw error;
        value = { wait: 'load' };
      }
      const kind = value?.wait ?? 'condition';
      if (waited?.kind !== kind) {
        if (waited) waited.end = performance.now();
        phases.push((waited = { kind, from: performance.now(), detail: kind === 'covered' ? value.detail : undefined }));
      }
      const left = end - performance.now();
      if (left <= 0) {
        phases.push({ ...phases.pop(), kind: 'limit', detail: kind });
        throw fail('timeout', late(value));
      }
      // At least a frame, so that two looks tell whether an element moves.
      await sleep(Math.min(Math.max(pause, kind === 'still' ? 20 : 0), left));
    }
    if (waited) waited.end = performance.now();
    return value;
  }

  #ready(name, given, timeout, phases) {
    return this.#until(timeout, phases, () => this.#ask(name, given), value => !value.wait, late);
  }

  async #aim({ target, position, force }, timeout, phases, { enabled = true, press = true } = {}) {
    const point = await this.#ready('ready', { target, position, force, enabled, press }, timeout, phases);
    return point;
  }

  async evaluate(params, { timeout }, phases) {
    const { function: source, argument, target, all, keep, handles = [] } = params;
    only(params, 'function', 'argument', 'target', 'all', 'handles', 'keep', 'control');
    const args = [{ value: argument }];
    const passed = handles.map(held);
    const run = async () => {
      let where;
      if (target) {
        const nodes = await this.#nodes(target, all, timeout, phases);
        for (const objectId of nodes) args.push({ objectId });
        if (nodes.length) where = { objectId: nodes[0] };
      }
      where ??= { executionContextId: await this.#context(timeout) };
      const answer = await this.#call(`(${source})`, [...args, ...passed], { ...where, awaitPromise: true, returnByValue: !keep });
      return keep ? this.#kept(answer) : (answer.value ?? null);
    };
    return this.#within(run(), timeout, 'the function did not end in time');
  }

  async wait_for_function(params, { timeout }) {
    only(params, 'function', 'argument', 'keep', 'handles');
    const begun = performance.now();
    for (;;) {
      const left = timeout - (performance.now() - begun);
      try {
        const args = [{ value: params.argument ?? { $: 'undefined' } }, { value: Math.max(left, 0) }, ...(params.handles ?? []).map(held)];
        const where = { executionContextId: await this.#context(left) };
        const answer = await this.#within(this.#call(`(${params.function})`, args, { ...where, awaitPromise: true, returnByValue: !params.keep }), left + 500, 'the function did not answer');
        if (answer.subtype === 'null' || answer.value === null) throw fail('timeout', 'the function did not become true');
        return params.keep ? this.#kept(answer) : answer.value;
      } catch (error) {
        if (!moved(error) || left <= 0) throw error;
        await sleep(20);
      }
    }
  }

  /// Where something is that stays in the page. A plain value has no place there, so its name says what it is.
  #kept({ objectId, subtype, type, value, unserializableValue }) {
    return { object: objectId ?? PLAIN + JSON.stringify(unserializableValue ? { unserializableValue } : { value }), is_undefined: type === 'undefined', is_element: subtype === 'node' };
  }

  async #context(timeout) {
    await this.#until(timeout, [], () => this.#main, Boolean, () => 'the page did not load');
    return this.#main;
  }

  /// The elements as the scripts of the page know them.
  async #nodes(target, all, timeout, phases) {
    const end = performance.now() + timeout;
    await this.#until(timeout, phases, () => this.#ask('read', { target, property: 'count' }), ({ value }) => all || value > 0, () => late({ wait: 'find' }));
    const executionContextId = await this.#own();
    const list = await this.#call('function (given) { return ownBrowser("nodes", given); }', [{ value: { target, all } }], { executionContextId, returnByValue: false });
    const { result } = await this.#send('Runtime.getProperties', { objectId: list.objectId, ownProperties: true });
    const wrong = result.find(one => one.name === 'invalid');
    if (wrong) throw fail('invalid', wrong.value.value);
    const found = result.filter(one => /^\d+$/.test(one.name)).map(async one => {
      const { node } = await this.#send('DOM.describeNode', { objectId: one.value.objectId });
      return (await this.#send('DOM.resolveNode', { backendNodeId: node.backendNodeId })).object.objectId;
    });
    const nodes = await Promise.all(found);
    // It went away between the two questions.
    if (!nodes.length && !all) return this.#nodes(target, all, Math.max(end - performance.now(), 0), phases);
    return nodes;
  }

  async #within(work, timeout, message) {
    const stop = new AbortController();
    try {
      return await Promise.race([work, sleep(Math.max(timeout, 0), null, { signal: stop.signal }).then(() => { throw fail('timeout', message); })]);
    } finally { stop.abort(); work.catch(() => {}); }
  }

  // ---- Going places

  async goto(params, { timeout }, phases) {
    only(params, 'url', 'until', 'referer');
    const from = performance.now();
    const going = this.#send('Page.navigate', { url: params.url, referrer: params.referer });
    const { loaderId, errorText } = await this.#within(going, timeout, `${params.url} did not answer`);
    if (errorText) throw fail('invalid', `${errorText} at ${params.url}`);
    if (loaderId) await this.#arrive(loaderId, params.until, timeout - (performance.now() - from), phases);
    return null;
  }

  async #arrive(loader, until = 'load', timeout, phases) {
    const state = LIFE[until] ?? fail('invalid', `'${until}' is no state of a page`);
    if (state instanceof Error) throw state;
    // A page can send the browser on to another one before it is done.
    await this.#until(timeout, phases, () => ({ wait: 'load', done: this.#loads.get(this.#loads.has(loader) ? loader : this.#loader)?.has(state) && (this.#loads.has(loader) || loader !== this.#loader) }),
      value => value.done, () => `the page did not get to '${until}'`);
  }

  async #leave(go, until, timeout, phases) {
    const before = this.#loader;
    const begun = performance.now();
    await go();
    const left = () => timeout - (performance.now() - begun);
    await this.#until(left(), phases, () => ({ wait: 'load', done: this.#loader !== before }), value => value.done, () => 'no new page came');
    await this.#arrive(this.#loader, until, left(), phases);
  }

  async reload(params, { timeout }, phases) {
    only(params, 'until');
    await this.#leave(() => this.#send('Page.reload'), params.until, timeout, phases);
    return null;
  }

  async traverse(params, { timeout }, phases) {
    only(params, 'delta', 'until');
    const begun = performance.now();
    const ask = (method, given) => this.#until(timeout, phases, () => this.#send(method, given), value => !value.wait, () => 'the page did not load');
    const { currentIndex, entries } = await ask('Page.getNavigationHistory');
    const entry = entries[currentIndex + params.delta];
    if (!entry) return null;
    const before = this.#loader;
    await ask('Page.navigateToHistoryEntry', { entryId: entry.id });
    // The entry can be one of the same document, which loads nothing.
    await this.#until(timeout, phases, async () => (await this.#send('Page.getNavigationHistory')).currentIndex === currentIndex + params.delta, Boolean, () => 'the page did not go there');
    if (this.#loader !== before) await this.#arrive(this.#loader, params.until, timeout - (performance.now() - begun), phases);
    return null;
  }

  async wait_for_load(params, { timeout }, phases) {
    only(params, 'until');
    const { until = 'load' } = params;
    const state = LIFE[until];
    if (!state) throw fail('invalid', `'${until}' is no state of a page`);
    const ready = { load: ['complete'], networkidle: ['complete'], domcontentloaded: ['interactive', 'complete'] }[until];
    await this.#until(timeout, phases, async () => ({ wait: 'load', done: this.#loads.get(this.#loader)?.has(state) !== false && !this.#stirred && (!ready || ready.includes(await this.#ask('loaded'))) }),
      value => value.done, () => `the page did not get to '${until}'`);
    return null;
  }

  /// A click or a key can send the page on. What comes next should then find the new one.
  async #followed(timeout, phases) {
    await this.#send('Runtime.evaluate', { expression: '1' }).catch(() => {});
    if (!this.#stirred) return;
    const from = performance.now();
    const end = from + Math.min(timeout, 5000);
    while (this.#stirred && performance.now() < end) await sleep(5);
    this.#stirred = false;
    phases.push({ kind: 'load', from, end: performance.now() });
  }

  // ---- What there is

  title(_, { timeout }, phases) { return this.#until(timeout, phases, () => this.#ask('title'), value => typeof value === 'string', () => 'the page did not load'); }
  content(_, { timeout }, phases) { return this.#until(timeout, phases, () => this.#ask('content'), value => typeof value === 'string', () => 'the page did not load'); }
  async read(params, { timeout }, phases) {
    only(params, 'property', 'name', 'target', 'control');
    return (await this.#ready('read', params, timeout, phases)).value;
  }
  async wait_for(params, { timeout }, phases) {
    only(params, 'state', 'target');
    await this.#ready('wait', { target: params.target, state: params.state ?? 'visible' }, timeout, phases);
    return null;
  }

  async expect(params, { timeout }, phases) {
    only(params, 'matcher', 'not', 'options', 'target', 'expected', 'name');
    const { not = false, options = {}, ...given } = params;
    for (const name of Object.keys(options)) if (!['timeout', 'inverted', 'ignoreCase', 'useInnerText', 'ratio', 'message'].includes(name) && options[name] != null && options[name] !== false) throw unsupported(`the option '${name}' of ${params.matcher}`);
    await this.#until(timeout, phases, () => this.#ask('judge', { ...given, options }),
      value => !value.missing && value.met === !not && !(value.wait === 'load'), value => (value.wait ? 'a page that loads' : value.missing ? 'nothing that fits' : value.saw));
    return null;
  }

  async screenshot(params, _, phases) {
    only(params, 'cssScale', 'hidesCaret', 'stopsAnimations', 'mask', 'target', 'fullPage');
    const from = performance.now();
    let clip;
    const settle = `(() => { const style = document.createElement('style'); style.textContent = '${params.hidesCaret ? '* { caret-color: transparent !important; }' : ''}${params.stopsAnimations ? '*, *::before, *::after { animation: none !important; transition: none !important; }' : ''}'; document.documentElement?.append(style); globalThis.ownStyle = style; })()`;
    const contextId = await this.#own();
    await this.#send('Runtime.evaluate', { expression: settle, contextId });
    try {
      if (params.target) {
        const { timeout } = _;
        await this.#aim({ target: params.target }, timeout, phases, { enabled: false }).catch(error => { if (error.code !== 'timeout' || !/covered|in front/.test(error.message)) throw error; });
        const { value: box } = await this.#ready('read', { target: params.target, property: 'box' }, timeout, phases);
        if (!box) throw fail('invalid', 'the element is not visible');
        const { cssVisualViewport: view } = await this.#send('Page.getLayoutMetrics');
        clip = { ...box, x: box.x + view.pageX, y: box.y + view.pageY, scale: 1 };
      } else if (params.fullPage) {
        const { cssContentSize } = await this.#send('Page.getLayoutMetrics');
        clip = { ...cssContentSize, scale: 1 };
      }
      if (clip && params.cssScale) clip.scale = 1 / this.metrics.deviceScaleFactor;
      else if (params.cssScale && this.metrics.deviceScaleFactor !== 1) throw unsupported(`the option 'cssScale' for the whole viewport`);
      const { data } = await this.#send('Page.captureScreenshot', { format: 'png', clip, captureBeyondViewport: !!clip });
      phases.push({ kind: 'evidence', from, end: performance.now() });
      return { data };
    } finally {
      await this.#send('Runtime.evaluate', { expression: 'globalThis.ownStyle?.remove()', contextId }).catch(() => {});
    }
  }

  // ---- Pointer and keys

  async #mouse(type, more = {}) {
    await this.#send('Input.dispatchMouseEvent', { type, x: this.#x, y: this.#y, modifiers: this.#held, buttons: this.#buttons, ...more });
  }
  async #press(button, clickCount) { this.#buttons |= BITS[button]; await this.#mouse('mousePressed', { button, clickCount }); }
  async #release(button, clickCount) { this.#buttons &= ~BITS[button]; await this.#mouse('mouseReleased', { button, clickCount }); }
  async #move({ x, y }) { this.#x = x; this.#y = y; await this.#mouse('mouseMoved'); }

  async click(params, { timeout }, phases) {
    only(params, 'target', 'button', 'clickCount', 'delay', 'modifiers', 'position', 'force', 'trial');
    const { button = 'left', clickCount = 1, delay = 0, modifiers = [], trial } = params;
    const point = await this.#aim(params, timeout, phases);
    const from = performance.now();
    await this.#holding(modifiers, async () => {
      await this.#move(point);
      if (trial) return;
      for (let count = 1; count <= clickCount; count++) {
        await this.#press(button, count);
        if (delay) await sleep(delay);
        await this.#release(button, count);
      }
    });
    phases.push({ kind: 'input', from, end: performance.now() });
    await this.#followed(timeout, phases);
    return null;
  }

  async hover(params, { timeout }, phases) {
    only(params, 'target', 'modifiers', 'position', 'force', 'trial');
    const point = await this.#aim(params, timeout, phases, { enabled: false });
    await this.#holding(params.modifiers ?? [], () => this.#move(point));
    return null;
  }

  async mouse_down(params) { only(params, 'button', 'count'); await this.#press(params.button ?? 'left', params.count ?? 1); return null; }
  async mouse_up(params) { only(params, 'button', 'count'); await this.#release(params.button ?? 'left', params.count ?? 1); return null; }
  async mouse_move(params) { only(params, 'x', 'y'); await this.#move(params); return null; }
  async wheel(params) { only(params, 'x', 'y'); await this.#mouse('mouseWheel', { deltaX: params.x, deltaY: params.y }); return null; }

  async #holding(names, work) {
    const before = this.#held;
    for (const name of names) this.#held |= MODIFIERS[name] ?? 0;
    try { await work(); } finally { this.#held = before; }
  }

  async fill(params, { timeout }, phases, event) {
    only(params, 'text', 'target', 'force');
    const { text, target } = params;
    const { secret, done, empty } = await this.#ready('field', { target, text }, timeout, phases);
    event('typing_into', { text, is_secret: secret });
    const from = performance.now();
    if (!done && text) await this.#send('Input.insertText', { text });
    else if (!done && !empty) await this.#key('Delete');
    phases.push({ kind: 'input', from, end: performance.now() });
    return { is_secret: secret };
  }

  async focus(params, { timeout }, phases) { only(params, 'target'); await this.#ready('focus', { target: params.target }, timeout, phases); return null; }
  async blur(params, { timeout }, phases) { only(params, 'target'); await this.#ready('blur', { target: params.target }, timeout, phases); return null; }
  async scroll_into_view(params, { timeout }, phases) { only(params, 'target'); await this.#ready('scroll', { target: params.target }, timeout, phases); return null; }
  async types_secret() { return { is_secret: await this.#ask('secret') }; }

  async press(params, { timeout }, phases) {
    only(params, 'key', 'target', 'delay');
    if (params.target) await this.#ready('focus', { target: params.target }, timeout, phases);
    const names = params.key.length > 1 ? params.key.split(/\+(?!$)/) : [params.key];
    const key = names.pop();
    for (const name of names) if (!(name in MODIFIERS)) throw fail('invalid', `'${name}' is no key to hold`);
    const from = performance.now();
    await this.#holding(names, () => this.#key(key, params.delay));
    phases.push({ kind: 'input', from, end: performance.now() });
    await this.#followed(timeout, phases);
    return null;
  }

  async key_down({ key }) { this.#held |= MODIFIERS[key] ?? 0; await this.#key(key, 0, 'down'); return null; }
  async key_up({ key }) { this.#held &= ~(MODIFIERS[key] ?? 0); await this.#key(key, 0, 'up'); return null; }
  async insert_text(params) { only(params, 'text'); await this.#send('Input.insertText', { text: params.text }); return null; }

  async #key(name, delay = 0, half) {
    const key = keyFor(name, this.#held);
    if (!key) {
      if ([...name].length > 1) throw fail('invalid', `there is no key '${name}'`);
      return this.#send('Input.insertText', { text: name });
    }
    const { text, commands, ...what } = key;
    if (half !== 'up') await this.#send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...what, text, unmodifiedText: text, commands, modifiers: this.#held });
    if (delay) await sleep(delay);
    if (half !== 'down') await this.#send('Input.dispatchKeyEvent', { type: 'keyUp', ...what, modifiers: this.#held });
  }

  async select(params, { timeout }, phases) {
    only(params, 'options', 'target');
    return (await this.#ready('choose', { target: params.target, options: params.options }, timeout, phases)).values;
  }

  // ---- Of the page itself

  async set_viewport({ width, height }) {
    await this.#send('Emulation.setDeviceMetricsOverride', { ...this.metrics, width, height });
    return null;
  }
  async add_init_script(params) { only(params, 'source'); await this.#send('Page.addScriptToEvaluateOnNewDocument', { source: params.source }); return null; }
  async close() { this.#chrome.forget(this.#id); await this.#chrome.send('Target.closeTarget', { targetId: this.target }); }
}

function late({ wait, detail }) {
  switch (wait) {
    case 'find': return detail ? `${detail} did not come` : 'nothing on the page fits';
    case 'visible': return `${detail} is not visible`;
    case 'enabled': return `${detail} is not enabled`;
    case 'still': return `${detail} keeps moving`;
    case 'covered': return `it is covered by ${detail}`;
    default: return 'the page did not load';
  }
}
