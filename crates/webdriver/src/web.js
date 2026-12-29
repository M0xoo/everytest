// What a test does to a page, by name. It answers { value } or { error: [kind, message] }.
(async (name, given) => {
    const KEY = 'element-6066-11e4-a52e-4f735466cecf';
    const kept = Symbol.for('everytest.elements');
    // With the document they go as well, and whoever still has one of them hears that it is stale.
    if (!window[kept]) {
        const began = Math.random().toString(36).slice(2);
        Object.defineProperty(window, kept, { value: { began, all: [], numbers: new WeakMap(), leaves: false } });
        const leaves = () => { window[kept].leaves = true; };
        if (window.navigation) {
            window.navigation.addEventListener('navigate', event => {
                if (!event.destination.sameDocument && event.downloadRequest === null) leaves();
            });
        } else {
            window.addEventListener('beforeunload', leaves);
        }
    }
    const known = window[kept];

    class Wrong extends Error {
        constructor(kind, message) {
            super(message);
            this.kind = kind;
        }
    }
    const keep = element => {
        if (!known.numbers.has(element)) known.numbers.set(element, known.all.push(element) - 1);
        return { [KEY]: `web.${known.began}.${known.numbers.get(element)}` };
    };
    const element = id => {
        const [, began, number] = String(id).split('.');
        const found = began === known.began ? known.all[number] : undefined;
        if (!found?.isConnected) throw new Wrong('stale', 'stale element not found in the current frame');
        return found;
    };
    const read = value => {
        if (Array.isArray(value)) return value.map(read);
        if (value === null || typeof value !== 'object') return value;
        if (KEY in value) return element(value[KEY]);
        if ('ELEMENT' in value) return element(value.ELEMENT);
        return Object.fromEntries(Object.entries(value).map(([key, value]) => [key, read(value)]));
    };
    const tell = (value, around = []) => {
        if (value === undefined || value === null || typeof value === 'function') return null;
        if (typeof value === 'number') return Number.isFinite(value) ? value : null;
        if (typeof value !== 'object') return typeof value === 'symbol' ? null : value;
        if (value.nodeType === Node.ELEMENT_NODE) return keep(value);
        if (around.includes(value)) throw new Wrong('script', 'the answer contains itself');
        const inner = [...around, value];
        if (Array.isArray(value) || value instanceof NodeList || value instanceof HTMLCollection) {
            return Array.from(value, value => tell(value, inner));
        }
        if (typeof value.toJSON === 'function') return value.toJSON();
        return Object.fromEntries(Object.keys(value).map(key => [key, tell(value[key], inner)]));
    };

    const text = of => of.innerText === undefined
        ? (of.textContent ?? '').trim()
        : of.innerText.replace(/\u00a0/g, ' ').split('\n').map(line => line.trim()).join('\n').trim();
    const isShown = of => {
        if (of === document.body || of === document.documentElement) return true;
        if (of.localName === 'option' || of.localName === 'optgroup') return isShown(of.closest('select') ?? document.body);
        if (of.localName === 'input' && of.type === 'hidden') return false;
        for (let one = of; one; one = one.parentElement ?? one.getRootNode().host) {
            const style = getComputedStyle(one);
            if (style.display === 'none' || style.opacity === '0') return false;
        }
        if (['hidden', 'collapse'].includes(getComputedStyle(of).visibility)) return false;
        const hasSize = one => {
            const { width, height } = one.getBoundingClientRect();
            if (width > 0 && height > 0) return true;
            if (getComputedStyle(one).overflow === 'hidden') return false;
            return Array.from(one.childNodes).some(child => child.nodeType === Node.TEXT_NODE
                ? child.data.trim() !== '' : child.nodeType === Node.ELEMENT_NODE && hasSize(child));
        };
        return hasSize(of);
    };
    const isOn = of => !of.matches(':disabled') && !of.closest('option:disabled');
    const isChosen = of => of.localName === 'option' ? of.selected : ['checkbox', 'radio'].includes(of.type) && of.checked;
    const YES_OR_NO = [
        'allowfullscreen', 'async', 'autofocus', 'autoplay', 'checked', 'controls', 'default', 'defer', 'disabled',
        'formnovalidate', 'hidden', 'inert', 'ismap', 'loop', 'multiple', 'muted', 'nomodule', 'novalidate', 'open',
        'playsinline', 'readonly', 'required', 'reversed', 'selected',
    ];

    const find = (using, value, around) => {
        const from = around === null ? document : element(around);
        const all = path => {
            const found = document.evaluate(path, from, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
            const nodes = Array.from({ length: found.snapshotLength }, (_, at) => found.snapshotItem(at));
            if (nodes.some(node => node.nodeType !== Node.ELEMENT_NODE)) throw new Error('it leads to something else than an element');
            return nodes;
        };
        const links = fits => Array.from(from.querySelectorAll('a')).filter(link => fits(text(link)));
        try {
            switch (using) {
                case 'css selector': return Array.from(from.querySelectorAll(value));
                case 'xpath': return all(value);
                case 'tag name': return Array.from(from.getElementsByTagName(value));
                case 'link text': return links(text => text === value.trim());
                case 'partial link text': return links(text => text.includes(value));
                // From clients that do not write them as CSS themselves.
                case 'id': return Array.from(from.querySelectorAll(`[id=${JSON.stringify(value)}]`));
                case 'name': return Array.from(from.querySelectorAll(`[name=${JSON.stringify(value)}]`));
                case 'class name': return Array.from(from.querySelectorAll(`.${CSS.escape(value)}`));
            }
        } catch (error) {
            throw new Wrong('selector', `invalid selector: ${using} \`${value}\`: ${error.message}`);
        }
        throw new Wrong('selector', `the locator strategy \`${using}\` is not supported in web views`);
    };

    const does = {
        find: (using, value, around) => find(using, value, around).map(keep),
        state: () => ({ ready: document.readyState, leaves: known.leaves }),
        title: () => document.title,
        url: () => location.href,
        source: () => document.documentElement.outerHTML,
        active: () => keep(document.activeElement ?? document.body),
        text: id => text(element(id)),
        name: id => element(id).tagName.toLowerCase(),
        displayed: id => isShown(element(id)),
        enabled: id => isOn(element(id)),
        selected: id => isChosen(element(id)),
        css: (id, name) => getComputedStyle(element(id)).getPropertyValue(name),
        property: (id, name) => tell(element(id)[name]),
        attribute: (id, name) => {
            const of = element(id);
            const plain = name.toLowerCase();
            if (plain === 'style') return of.style.cssText;
            if (plain === 'checked' || plain === 'selected') return isChosen(of) ? 'true' : null;
            if (YES_OR_NO.includes(plain)) return of.hasAttribute(plain) || of[plain] === true ? 'true' : null;
            const property = of[{ class: 'className', for: 'htmlFor' }[plain] ?? name];
            const isPlain = property !== undefined && property !== null && !['object', 'function'].includes(typeof property);
            if (isPlain && (plain === 'value' || !of.hasAttribute(name) || ['href', 'src'].includes(plain))) return String(property);
            return of.getAttribute(name);
        },
        rect: id => {
            const { x, y, width, height } = element(id).getBoundingClientRect();
            return { x: Math.round(x + scrollX), y: Math.round(y + scrollY), width: Math.round(width), height: Math.round(height) };
        },
        // Where to press, or null for what a page has no place for.
        reach: async id => {
            const of = element(id);
            if (of.localName === 'option') {
                const list = of.closest('select');
                if (!isOn(of) || !list || !isOn(list)) return null;
                list.focus();
                const chosen = list.multiple ? !of.selected : true;
                if (of.selected !== chosen) {
                    of.selected = chosen;
                    list.dispatchEvent(new Event('input', { bubbles: true }));
                    list.dispatchEvent(new Event('change', { bubbles: true }));
                }
                return null;
            }
            of.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
            const box = Array.from(of.getClientRects()).find(({ width, height }) => width > 0 && height > 0);
            if (!box || !isShown(of)) throw new Wrong('interactable', 'element not interactable: element has zero size');
            const [left, right] = [Math.max(0, box.left), Math.min(innerWidth, box.right)];
            const [top, bottom] = [Math.max(0, box.top), Math.min(innerHeight, box.bottom)];
            const [x, y] = [(left + right) / 2, (top + bottom) / 2];
            const hit = of.getRootNode().elementFromPoint(x, y);
            if (!hit || !(of.contains(hit) || hit.contains(of) && hit.localName === 'label')) {
                const start = one => one?.cloneNode(false).outerHTML ?? 'nothing';
                throw new Wrong('intercepted', `element click intercepted: ${start(of)} is not clickable at point (${Math.round(x)}, ${Math.round(y)}). Other element would receive the click: ${start(hit)}`);
            }
            return { x, y };
        },
        focus: id => {
            const of = element(id);
            if (!isShown(of) && of.type !== 'file') throw new Wrong('interactable', 'element not interactable');
            if (of.type === 'file') throw new Wrong('unsupported', 'files cannot be chosen in web views yet');
            if (document.activeElement !== of) {
                of.focus();
                if (typeof of.value === 'string' && 'setSelectionRange' in of) {
                    // Some kinds of field have no selection.
                    try { of.setSelectionRange(of.value.length, of.value.length); } catch { /* it is where it is */ }
                } else if (of.isContentEditable) {
                    getSelection().selectAllChildren(of);
                    getSelection().collapseToEnd();
                }
            }
            if (document.activeElement !== of && !of.contains(document.activeElement)) throw new Wrong('interactable', 'element not interactable');
        },
        clear: id => {
            const of = element(id);
            if (!isOn(of) || of.readOnly) throw new Wrong('state', 'invalid element state: Element is not currently interactable and may not be manipulated');
            if (!('value' in of) && !of.isContentEditable) throw new Wrong('state', 'invalid element state');
            of.focus();
            const had = of.isContentEditable ? of.innerHTML : of.value;
            if (of.isContentEditable) of.innerHTML = '';
            else of.value = '';
            if (had !== '') {
                of.dispatchEvent(new Event('input', { bubbles: true }));
                of.dispatchEvent(new Event('change', { bubbles: true }));
            }
            of.blur();
        },
        script: async (source, values, limit, answersLater) => {
            const late = new Promise((_, refuse) => setTimeout(() => refuse(new Wrong('late', `script timeout: no answer in ${limit} ms`)), limit));
            const run = new Function(source);
            const passed = read(values);
            let answer;
            try {
                answer = await Promise.race([late, answersLater
                    ? new Promise((done, refuse) => {
                        try { run.apply(null, [...passed, done]); } catch (error) { refuse(error); }
                    })
                    : run.apply(null, passed)]);
            } catch (error) {
                throw error instanceof Wrong ? error : new Wrong('script', `javascript error: ${error?.message ?? error}`);
            }
            return tell(answer);
        },
        go: way => { history.go(way); },
    };
    try {
        return { value: await does[name](...given) ?? null };
    } catch (error) {
        return { error: [error.kind ?? 'script', error.message] };
    }
})
