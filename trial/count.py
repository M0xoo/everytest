# usage: count.py <lines of GAPS> <folder of the projects>
import collections, json, re, sys
root = sys.argv[2].rstrip('/') + '/'
METHODS = '''addLocatorHandler ariaSnapshot bringToFront consoleMessages pageErrors evaluateHandle exposeBinding exposeFunction frame frames mainFrame
frameLocator opener pause pdf removeLocatorHandler requests routeFromHAR routeWebSocket setContent video waitForNavigation workers elementHandle elementHandles
contentFrame highlight describe waitForFunction newCDPSession serviceWorkers setDefaultTimeout setDefaultNavigationTimeout setHTTPCredentials contexts version
browserType isConnected newBrowserCDPSession startTracing sizes timing serverAddr securityDetails headerValues args timestamp element'''.split()
WAYS = {name: re.compile(r'\.%s\s*(?:<[^()<>]*>)?\(' % name) for name in METHODS}
WAYS['describe'] = re.compile(r'(?<!test)\.describe\s*\(')
WAYS |= {name + '.': re.compile(r'\.%s\.' % name) for name in ('clock', 'tracing', 'coverage', 'localStorage', 'sessionStorage')}
kind = lambda what: what if what.endswith('()') else re.sub(r"'[^']*'", "'…'", what)
tests, node, errors, calls = (collections.defaultdict(set) for _ in range(4))
reasons, alone, own = collections.defaultdict(set), collections.defaultdict(set), collections.defaultdict(set)
texts = {}
def uses(path):
    if path not in texts:
        try: text = open(path, errors='replace').read()
        except OSError: text = ''
        texts[path] = {name for name, way in WAYS.items() if way.search(text)}
    return texts[path]
found, slow, whole, stopped = {}, collections.defaultdict(list), 0, []
for line in open(sys.argv[1], errors='replace'):
    if line.startswith('STOPPED '):
        _, code, rest = line.split(' ', 2); stopped.append((code, rest.strip()[len(root):])); continue
    whole += 'ALL READ' in line
    if 'FOUND ' in line:
        _, number, folder = line[line.index('FOUND '):].split(); found['/'.join(folder[len(root):].split('__'))] = int(number)
    if 'GAPS {' not in line: continue
    try: said = json.loads(line[line.index('GAPS {') + 5:])
    except ValueError: continue  # cut off in the middle
    project = '/'.join(said['test'][len(root):].split('/')[0].split('__'))
    tests[project].add(said['test']); slow[project].append(said.get('ms', 0))
    if said['error']:
        errors[kind(said['error'])[:80]].add(said['test']); continue
    if not said['gaps']: continue
    node[project].add(said['test'])
    kinds = {kind(what) for _, _, what in said['gaps']}
    for one in kinds: reasons[one].add((project, said['test']))
    if len(kinds) == 1: alone[next(iter(kinds))].add(said['test'])
    for file, _, what in said['gaps']:
        if file == said['test']: own[kind(what)].add(said['test'])
    for name in set().union(*(uses(file) for file in said['files'] if '/node_modules/' not in file)): calls[name].add((project, said['test']))
count = lambda groups: sum(map(len, groups.values()))
print(f'{count(tests)} test files of {len(tests)} projects; {count(node)} of {len(node)} projects go to Node; {count(errors)} cannot be read')
print('all were read' if whole else 'STOPPED EARLY'); print(f'{len(stopped)} files were not read to the end (124: longer than 20 s, 134: more memory than 3.5 GB, 101: panic)'); [print('  ', *one) for one in stopped[:60]]; print('without a test read:', *sorted(set(found) - set(tests)))
print('\nPROJECT candidates | read | go to Node | ms to read one, middle and most'); [print(f'{p} {found.get(p)} | {len(t)} | {len(node[p])} | {sorted(slow[p])[len(slow[p]) // 2]} {max(slow[p])}') for p, t in sorted(tests.items(), key=lambda x: -len(node[x[0]]))]
print('\nREASON | projects | test files | in the test file itself | only reason')
for what, at in sorted(reasons.items(), key=lambda x: -len(x[1])): print(f'{what} | {len({p for p, _ in at})} | {len(at)} | {len(own[what])} | {len(alone[what])}')
print('\nMISSING IN NODE | projects | test files that go to Node and reach a file that calls it')
for name, at in sorted(calls.items(), key=lambda x: -len(x[1])): print(f'{name} | {len({p for p, _ in at})} | {len(at)}')
print('\nCANNOT BE READ'); [print(f'{len(t)} {what}') for what, t in sorted(errors.items(), key=lambda x: -len(x[1]))[:25]]
