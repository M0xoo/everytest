#!/usr/bin/env python3
"""mender: repairs two simple faults by rule. No model.

It also writes a one-word file when the task is exactly that, as `plugin check` asks.

Reads the task from stdin, works in the current folder, prints what it does and,
last, what it did.

  1. A test reads `terminal.output()` before the program has ended.
  2. A Python program prints a word that is one or two letters off what the test looks for.
"""
import difflib, pathlib, re, sys

RUN = re.compile(r"""terminal\.run\(\s*['"]python3 ([\w./-]+\.py)""")
SEEN = re.compile(r"""getByText\(\s*(['"])(.*?)\1""")
# The small task that `everytest plugin check` gives an agent.
FILE = re.compile(r"Write a file called (\w[\w.-]*) with the word (\w+) in it into this folder\.")


def tests(task):
    """The test file of the heading `# tests/a.spec.ts:3 › title`; the task names others too."""
    named = re.search(r"^# (\S+\.spec\.ts):\d+ ›", task, re.M)
    path = pathlib.Path(named.group(1)) if named else None
    inside = path and not path.is_absolute() and ".." not in path.parts
    return [path] if inside and path.is_file() else []


def wait_for_end(path):
    lines, out, waited = path.read_text().splitlines(True), [], False
    changed = False
    for line in lines:
        if re.match(r"\s*test(\.\w+)?\(", line):
            waited = False
        if "waitForExit" in line:
            waited = True
        if "terminal.output()" in line and not waited:
            out.append(line[:len(line) - len(line.lstrip())] + "await terminal.waitForExit();\n")
            waited = changed = True
        out.append(line)
    if changed:
        path.write_text("".join(out))
        return f"{path}: the test now waits for the program to end before it reads the output."


def wrong_word(path):
    program = None
    for line in path.read_text().splitlines():
        run = RUN.search(line)
        if run:
            program = pathlib.Path(run.group(1))
        seen = SEEN.search(line)
        if not (seen and program and program.is_file()):
            continue
        source = program.read_text()
        words = set(re.findall(r"[A-Za-z]{3,}", source))
        for wanted in re.findall(r"[A-Za-z]{3,}", seen.group(2)):
            if wanted in words:
                continue
            close = difflib.get_close_matches(wanted, words, n=1, cutoff=0.75)
            if close:
                program.write_text(re.sub(rf"\b{close[0]}\b", wanted, source))
                return f"{program}: changed the word '{close[0]}' to '{wanted}', which {path} looks for."


def main():
    task = sys.stdin.read()
    asked = FILE.match(task)
    if asked:
        name, word = asked.groups()
        pathlib.Path(name).write_text(word + "\n")
        print(f"Wrote {name}.")
        return
    for path in tests(task):
        print(f"Reads {path}", flush=True)
        done = wait_for_end(path) or wrong_word(path)
        if done:
            print(done)
            return
    print("I found no fault that my rules can repair, and changed nothing.")


main()
