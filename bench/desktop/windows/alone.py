"""What the apps take without any tool: each is started, waited for until its window is there, and asked to close.

    python alone.py FOLDER APP...
"""

import ctypes, subprocess, sys, time
from ctypes import wintypes

user = ctypes.windll.user32
VISIT = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
WM_CLOSE = 0x10


def window_of(process):
    found = []

    def visit(window, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(window, ctypes.byref(owner))
        if owner.value == process and user.IsWindowVisible(window):
            found.append(window)
        return not found

    user.EnumWindows(VISIT(visit), 0)
    return found and found[0]


folder, *apps = sys.argv[1:]
for number, app in enumerate(apps):
    start = time.perf_counter()
    process = subprocess.Popen(f"{folder}/{app}.exe", stdout=subprocess.DEVNULL)
    while not (window := window_of(process.pid)):
        time.sleep(0.001)
    user.PostMessageW(window, WM_CLOSE, 0, 0)
    process.wait(10)
    print(f"pass\t{(time.perf_counter() - start) * 1000:.0f}\t{app} {number}\t")
