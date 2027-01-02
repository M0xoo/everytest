# Tests written for Appium

Such tests are programs in Java, Python, JavaScript, C# or Ruby that send WebDriver commands over HTTP. `everytest appium` answers
them in Appium's place and drives the device through EveryTest's own plugins. The tests stay as they are:

```sh
everytest appium                    # instead of `appium`, on the same port
everytest appium -- npm run e2e     # or: start it, run this, stop it
```

## Design

- **Server.** HTTP/1.1 on `127.0.0.1:4723`, with and without the old prefix `/wd/hub`. Another address has to be asked for with
  `--address`. Requests that a web page sends are refused.
- **Sessions.** The capabilities say which plugin a session gets: `platformName: Android` is `plugins/android`. Each session has a
  device for itself. Several at once get several emulators, up to `--devices`, and one more waits until a device is free. A real
  phone is only used if `appium:udid` names it.
- **Elements.** A command looks at the whole screen once and finds what it needs here, in Rust: identifiers, XPath over the tree of
  the app, `UiSelector`. An element is known by what the system calls it. If that is gone it is looked for again the way it was found,
  and otherwise is a stale element reference.
- **Waiting.** As Appium does, every answer about the screen waits until the app has been quiet for half a second, or ten seconds at
  most, and `waitForIdleTimeout` changes that. Answering sooner is not safe: a list that still loads has another first row a moment
  later, and a button is still off. Two things are added. What was just done counts as a change, so that a slow app is not taken for a
  quiet one. And the device looks again right before the finger comes down: if the element is not at its place any more, it is
  looked for again instead of hitting what is there now.
- **Web views.** `contexts` lists the web views that let themselves be debugged. In one of them the browser plugin joins the page over
  the socket that the web view opens on the device, so there is no chromedriver to match with its version. Elements are kept in the
  page, and with a new document they are stale. Frames, pointer actions, files and setting cookies are refused there for now, and
  dialogs that JavaScript opens are not handled.
- **Evidence.** A session is what a test is to the rest of EveryTest: it has steps, one for each command, with the locator, the time
  and the error, and a picture of the screen when a command fails. `appium:name`, or the name that a cloud capability gives, is its
  title. A server cannot know what the test asserts, so a session is not reported as passed or failed.
- **What is missing says so.** A command or `mobile:` command that is not there is answered with `unknown command` and its name.
  A capability that would change the test and is not supported refuses the session.

What cannot work: `appium:automationName` of drivers and plugins that others write (Espresso, Flutter, image search), as their code
runs inside of Appium. JavaScript that starts Appium itself through its Node API has to be told the address instead.

Running WebdriverIO's specs inside of EveryTest's engine is left out for now: nearly all the time should go into the device and
the waiting, whatever runs the specs. That has not been measured yet.

## How it is compared

`compare.py` runs the same tests of Appium's client with both servers on one emulator. That a test passes with both proves little, so
each command that changes something is judged by its effect: the log of the app, its files, the permissions, what is in front, the
rotation and the keyboard, all read with `adb` and not through the server. The effect has to be the same with both, after the first
and after the second time, and an EveryTest that says "done" and does nothing has to be caught. How fast a finger moves is not
compared, only where it goes and whether it is held. Places may be two pixels apart, and a list that was flung three rows: with Appium
alone the same gesture ended at row 4 in one run and at row 10 in another. What Appium itself does in several ways over several rounds is
counted apart: a command whose effect differs runs three more times with each. It counts as Appium's own
varying only if Appium did not do the same each time and EveryTest did, and that was one of the things Appium did. The keyboard of an
earlier test does not count where neither tool changed it. Each tool opens one session before the tests: the first one puts Appium's own
app in front for a moment.

`mobile: scrollGesture` is the one command that EveryTest does in its own way, and it is not counted as proven. With both, the finger goes
the same way and stands still before it lifts. But Appium's stops at once, and Android's lists then still see a speed left over from
before, between 0 and 1770 pixels a second: the list rolls on by none to seven rows, by chance. With EveryTest the finger slows down first,
and the list stays where the finger left it, each time. A finger that stops at once was tried: the list then rolled on by chance as well,
and in 6 of 24 scrolls a little back. The comparison fails if anything else is different, or if EveryTest does not do the same each time.

`mobile: type` and `mobile: performEditorAction` take the place of the phone's keyboard for a moment, with both tools. Appium's Shift and
its text get to the app on two ways, so their order is not compared. And now and then Android loses the usual keyboard in the switch:
EveryTest has to bring it back each time, while with Appium that is not counted as a difference.

On iOS, Appium types while the keyboard is still coming up, and sometimes the app has all of the text before. EveryTest types once the
field has the keyboard. When the keyboard came is therefore not compared there, only that it did.

The camera of the emulator needs a place for an image, which `appium.yml` gives it before the emulator starts.

`test_moving.py` touches what is still on its way: a sheet that slides in, rows that push others down, a screen that another one with
the same id replaces, a button that is off at first. What counts is what was hit. Where Appium itself fails, or does not do the same
each time, that is counted apart and not as proven. Each also runs while the emulator is so busy that it is slow.

`test_fingers.py` needs a phone that knows a finger, which `python test_fingers.py` teaches it. The phone keeps a PIN after that, so it
runs on one of its own.

`test_web.py` does the same as the commands for a page in a web view, which says in the log of the app what is done to it.

`used.json` says how often each of 35 projects makes a call, without their names, and which tests prove that call. From it comes how
much of what they use is proven, and by name what is not.

## What tests use

Counted in the end-to-end tests of 35 open source projects, by how many of them use something.

| Projects | |
|---|---|
| 30 and more | click, find one or many, text, by id, is displayed |
| 25 to 29 | type, by accessibility id, by XPath, screenshot, attributes, execute script, place and size, size of the window |
| 20 to 24 | clear, start and stop an app, by class name, is enabled, pointer actions, keys and back |
| 15 to 19 | `-android uiautomator`, page source, links, the keyboard |
| 10 to 14 | contexts of web views, activities, alerts, iOS predicates, orientation, install and remove, settings, implicit wait, state of an app |
| 5 to 9 | clipboard, is selected, iOS class chains, reset, files, by name, `UiScrollable`, biometrics, logs |
| fewer | network, background, recording, notifications, place on earth, facts about the device, gestures by `mobile:` commands, lock |

In XPath they use `contains`, `or`, `and`, `starts-with`, `not`, `following-sibling`, `ancestor`, `normalize-space` and `text`; in
`UiSelector` `resourceId`, `text`, `textContains`, `description`, `className`, `scrollable` and `childSelector`.
