# usage: watch.py <out>. Adds up the processor time of every process that appears while it runs, by what it is.
import collections, json, os, re, signal, sys, time
tick = os.sysconf('SC_CLK_TCK')
def read(path):
    try:
        with open(path, 'rb') as f: return f.read().decode(errors='replace')
    except OSError: return ''
def pids(): return {int(p) for p in os.listdir('/proc') if p.isdigit()}
def busy():
    user, nice, system, _, _, irq, soft = map(int, read('/proc/stat').split('\n')[0].split()[1:8])
    return (user + nice + system + irq + soft) / tick
def kind(line):
    words = line.split('\0'); name = os.path.basename(words[0])
    found = re.search(r'--type=([\w-]+)', line)
    if 'chrom' in words[0] and 'everytest' not in name or 'headless_shell' in words[0]: return 'browser: ' + (found[1] if found else 'main')
    if name.startswith('everytest'): return name + (' session' if 'session' in line else '')
    if name == 'node': return 'node: ' + ' '.join(os.path.basename(w) for w in words[1:4] if w and not w.startswith('-'))[:50]
    return name or 'gone'
before, began, start = pids() | {os.getpid()}, busy(), time.time()
seen = {}
going = True
def stop(*_):
    global going; going = False
signal.signal(signal.SIGTERM, stop)
while going:
    for pid in pids() - before:
        stat = read(f'/proc/{pid}/stat')
        if not stat: continue
        rest = stat.rsplit(')', 1)[1].split()
        used = (int(rest[11]) + int(rest[12])) / tick
        key = (pid, rest[19])
        old = seen.get(key)
        line = read(f'/proc/{pid}/cmdline')
        # A process has another command line until it becomes the program it is meant to be.
        seen[key] = (kind(line) if line else old[0] if old else 'gone', used)
    time.sleep(0.05)
sums = collections.Counter(); count = collections.Counter()
for what, used in seen.values(): sums[what] += used; count[what] += 1
json.dump({'seconds': time.time() - start, 'machine': busy() - began, 'sums': sums, 'count': count}, open(sys.argv[1], 'w'))
