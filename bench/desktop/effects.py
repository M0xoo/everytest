"""What was done to the apps, read from what they wrote into the folder EFFECTS themselves and not from what a tool says.

    python3 effects.py EVERYTEST RIVAL [PLANTED]

Runs the same actions, once and twice each, with both commands. With PLANTED, a build made by plant.py, it also proves that an action
that does nothing is noticed.
"""

import os, re, subprocess, sys
from collections import Counter
from pathlib import Path

ACTIONS = ["click", "double", "context", "key", "text", "scroll", "menu", "drag"]
SUBJECT = re.compile(r"(?:text|value|place) of [^=]*=")


def run(command, **env):
    """The output of a command, and what each app that it started wrote."""
    folder = Path(os.environ["EFFECTS"])
    folder.mkdir(parents=True, exist_ok=True)
    for file in folder.glob("*.log"):
        file.unlink()
    said = subprocess.run(command, shell=True, capture_output=True, encoding="utf-8", timeout=600, env={**os.environ, **env})
    return said.stdout + said.stderr, [file.read_text(encoding="utf-8").splitlines() for file in folder.glob("*.log")]


def summary(logs, places=True):
    """The same for the same effects. Of steps towards one end, such as the letters of a text, only the last counts."""
    apps = Counter()
    for lines in logs:
        lines = [line for line in lines if places or not line.startswith("place of ")]
        subjects = [SUBJECT.match(line) for line in lines] + [None]
        names = [subject and subject[0] for subject in subjects]
        kept = tuple(line for at, line in enumerate(lines) if not names[at] or names[at] != names[at + 1])
        if kept:
            apps[kept] += 1
    return apps


def difference(mine, theirs):
    parts = [("only with everytest", mine - theirs), ("only with the rival", theirs - mine)]
    return "\n".join(f"{who}, {count} x: {' | '.join(lines)}" for who, apps in parts for lines, count in apps.items())


if __name__ == "__main__":
    everytest, rival, *planted = sys.argv[1:]
    theirs_said, theirs = run(rival)
    mine_said, mine = run(everytest)
    theirs, mine = summary(theirs), summary(mine)
    is_proven = bool(theirs) and theirs == mine
    print(f"{theirs.total()} apps wrote something with the rival, {mine.total()} with everytest: {'the same' if is_proven else 'NOT THE SAME'}")
    if not is_proven:
        print(difference(mine, theirs), theirs_said, mine_said, sep="\n")
    for action in ACTIONS if planted else []:
        said, logs = run(planted[0], PLANTED=action)
        is_caught = summary(logs) != mine
        is_proven &= is_caught
        print(f"{action} does nothing: {'caught' if is_caught else 'NOT CAUGHT'} by what the apps wrote; {len(re.findall(r'^ +✓ [^ ]+[.]ts:', said, re.M))} tests pass all the same")
    if planted:
        is_same = summary(run(planted[0])[1]) == mine
        is_proven &= is_same
        print(f"the same build with no mistake chosen: {'the same' if is_same else 'NOT THE SAME'}")
    sys.exit(not is_proven)
