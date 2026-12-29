# Swapping the app under a kept test

Draft for the lead, 2026-12-29. Read from the code; nothing here has been measured yet.

## The idea

Everything a test drives has a **last start**: a page its last load, an app its last launch, a terminal its last `run`. To swap the app: stop it, put the new one in place, put its data back **as it was at that start**, start it, repeat the steps since. The web already works this way (`loaded_at` and `stored` in `journal.rs`). The rest is the same rule for other things.

Putting the data back matters. A new build installed over the old one keeps what the steps since the start have written. "Add milk" repeated on that gives two milks, and a right fix looks wrong.

## The ladder

The same command again tries these in order and stops at the first that gets past the failed step:

1. The test changed: go on as things are (today).
2. Load the page again, repeat the steps since (today, but only if the test did not change).
3. **New:** restart our `webServer`, or swap the app, and repeat the steps since.
4. Start over, and say why.

- **Test and app both changed:** step 1, then 2, then 3. Today this starts over after step 1.
- **Time:** each step may take as long as the test took to get there plus 0.5 s (`patience`, as today). Once the ladder has used the time of a start from the beginning, it goes to 4.
- **The whole run from the start stays the one that counts.**

## 1. Web

- **Noticing:** no watching and no `watch` list. A server with hot reload passes at step 2 and is never restarted. One without fails there again, and that is the sign. If a restart helped once, the session does step 3 before step 2 from then on.
- **Restart:** `Running::stop` already waits until the port is free. Then the same command, folder, environment and port. A command that builds first (`npm run build && npm run preview`) builds again.
- **The page** stays open, and loads again with its storage from its last load.
- **A server that keeps logins or orders in memory** loses them. The steps then fail earlier than before, so it starts over: "the server forgot what the test had done".
- **A server we did not start** (`reuseExistingServer`) is never touched: "restart the server on port 3000 yourself".
- **Several pages:** repeat from the oldest of their last loads. Later, if somebody needs it.

## 2 and 3. Phones, desktop, terminal

| | New build | Data as of the last start | Start |
|---|---|---|---|
| iPhone simulator | `simctl install` without uninstalling | copy of the app's data folder (a clone on APFS); not the keychain | as last launched |
| Android | `pm install -r`, as today | `run-as` and `tar`; only builds that can be debugged | as last launched |
| Desktop | the same path | only folders named in `data` | same arguments, environment, folder |
| Terminal | the same command | only folders named in `data` | same size, environment, folder |

The copy is made at each start, and only when the test can be kept (one test, not in CI). If a plugin cannot put the data back, it starts over. Window size and position are not restored.

## 4. Where the new build comes from

- **The path is known:** `app` in `androidOptions`, `iosOptions` and `desktopOptions`; for a terminal, the command itself.
- **New, for desktop and terminal:** `data: ['path']`.
- **Build command: not at first.** Whoever fixed the app builds it. If neither the test nor the build changed, we say so: "nothing changed since: neither the test nor build/app-debug.apk. Did you build it?" If that is not enough: one key `build: './gradlew assembleDebug'` beside `app`, run by the engine before the swap.
- **For plugins, no new protocol version:** an internal action `swap` (like `view`), and an event `started`, sent before the answer of the action that started something. A plugin without `swap` starts over as today, unless all its steps since the last start only read.

## 5. Steps that act twice

- **Repeating is never worse than starting over**, which does *every* step again. The ladder can do the steps since the last start up to twice more than that.
- **A wrong pass** is caught by the whole run from the start. **A wrong failure** (two orders in the list) is not reported: it goes to step 4.
- **We refuse, and start over, when:** the data cannot be put back; the test listens to its page (today's `cannot_repeat`); a plugin that cannot swap has acted since the last start.
- **We say what was sent again:** "Repeated 3 steps since the last load; POST /orders was sent again." No refusal for a POST: logins, searches and statistics use it too.

## 6. What it saves, and the order

What the code and the examples show:

- **Web:** saves everything before the last load. Today a fix in an app without hot reload saves nothing: it fails once more, then starts over.
- **Phones and desktop:** little. In our examples 2 of 23 tests start their app a second time (Android 0 of 7, iPhone 1 of 9, desktop 1 of 7). For the others the last start is the first one, so *all* steps are repeated and only hooks and fixtures are saved. The simulator already stays on between runs.
- **Terminal:** 9 `run` calls in 11 tests, so also about one start each.

Order:

1. **Server restart and "both changed"** (steps 2 and 3 for the web): the largest gain, no new setting, engine only. The core self-test `carry-on.spec.ts` already counts every request.
2. **Say "nothing changed. Did you build it?"** for all plugins.
3. **Measure** on GitHub, one example each, starting over against a swap done by hand: a server without hot reload, the iPhone example, the notes app, a terminal program.
4. **`swap` and `started`, first for the iPhone**, only if the measurement saves 2 s or more. Then desktop and terminal; Android last, as its data is the hardest to put back.

## To decide

1. Is it right to build 1 and 2 now, and the plugins only after measuring? I recommend it.
2. No `build` setting at first? I recommend it.
