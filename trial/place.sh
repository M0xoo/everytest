#!/bin/bash
# What the two places are, and what it costs to use shared memory in each.
echo '```'; nproc; uname -r; df -h /dev/shm /tmp; mount | grep -E ' (/dev/shm|/tmp|/) '; ulimit -a | grep -i file
for f in enabled shmem_enabled defrag; do echo "$f: $(cat /sys/kernel/mm/transparent_hugepage/$f)"; done; echo '```'
python3 - <<'P'
import mmap, os, statistics, time
print('| place | size | open, set the size, unlink: µs | first write of all pages: µs | second write: µs |\n|---|---|---|---|---|')
for size in 4096, 1 << 16, 1 << 20, 4 << 20:
    for place in '/dev/shm', '/tmp':
        rows = []
        for _ in range(200):
            a = time.perf_counter(); path = f'{place}/probe'; f = os.open(path, os.O_CREAT | os.O_RDWR | os.O_EXCL); os.ftruncate(f, size); os.unlink(path)
            b = time.perf_counter(); m = mmap.mmap(f, size); data = bytes(size); c = time.perf_counter(); m[:] = data
            d = time.perf_counter(); m[:] = data; e = time.perf_counter(); m.close(); os.close(f); rows.append((b - a, d - c, e - d))
        print(f'| {place} | {size >> 10} KB | ' + ' | '.join(f'{statistics.median(r[i] for r in rows) * 1e6:.0f}' for i in range(3)) + ' |')
P
