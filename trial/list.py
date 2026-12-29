# usage: list.py <folder of the projects> <most files of each>: test files, one of each project in turn
import os, re, sys
root, most = sys.argv[1], int(sys.argv[2])
NAME = re.compile(r'\.(spec|test|e2e|setup|pw|e2e-spec)\.(ts|tsx|js|jsx|mjs|mts|cjs)$')
OTHERS = ["'vitest'", '"vitest"', '@jest/globals', "'bun:test'", "'node:test'"]
chosen = []
for project in sorted(os.listdir(root)):
    found = []
    for folder, folders, files in os.walk(os.path.join(root, project)):
        folders[:] = [name for name in folders if name not in ('node_modules', '.git')]
        for name in files:
            path = os.path.join(folder, name)
            if not NAME.search(name) or not os.path.isfile(path): continue
            text = open(path, errors='replace').read()
            if ('playwright' in text or 'async ({' in text) and not any(other in text for other in OTHERS): found.append(path)
    found.sort()
    print('FOUND', len(found), os.path.join(root, project), file=sys.stderr)
    count = min(most, len(found))
    chosen.append([found[at * len(found) // count] for at in range(count)])
for turn in range(most):
    for files in chosen:
        if turn < len(files): print(files[turn])
