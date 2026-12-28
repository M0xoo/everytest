import collections, glob, os, re, sys
# What the browser did with its shared memory: how many files, how large, and what the calls cost.
for path in sorted(glob.glob(os.path.join(sys.argv[1], "*.strace"))):
    calls, sizes = collections.defaultdict(list), []
    for line in open(path, errors="replace"):
        if not re.search(r"\.(org\.chromium|com\.google)", line): continue
        found = re.match(r"\d+\s+(\w+)\((.*)<([\d.]+)>$", line.strip())
        if not found: continue
        name, rest, time = found[1], found[2], float(found[3])
        place = "/dev/shm" if "/dev/shm" in rest else "/tmp" if "/tmp" in rest else "elsewhere"
        calls[(place, name)].append(time)
        size = re.search(r">, (?:0, 0, )?(\d+)\)", rest)
        if name in ("ftruncate", "fallocate") and size: sizes.append(int(size[1]))
    print(f"\n{os.path.basename(path)}: {len(sizes)} sizes set, {sum(sizes) / 2**20:.0f} MB together, largest {max(sizes, default=0) / 2**20:.1f} MB")
    print('\n' + ', '.join(f'{n} x {size / 1024:.0f} KB' for size, n in collections.Counter(sizes).most_common(12)) + '\n\n| place | call | times | together ms |\n|---|---|---|---|')
    for (place, name), times in sorted(calls.items()): print(f"| {place} | {name} | {len(times)} | {sum(times) * 1000:.1f} |")
