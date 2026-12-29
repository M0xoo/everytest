// Every dialog of UserNotificationCenter: when it comes, what it says, its picture. It is answered after `stays` ms.
ObjC.import('AppKit');
ObjC.import('CoreGraphics');
ObjC.bindFunction('CFMakeCollectable', ['id', ['void *']]);
const say = (line) => $.NSFileHandle.fileHandleWithStandardOutput.writeData($(`WHO ${Date.now()} ${line}\n`).dataUsingEncoding(4));
const windows = () => ObjC.deepUnwrap($.CFMakeCollectable($.CGWindowListCopyWindowInfo(1, 0)));
const front = () => ObjC.unwrap($.NSWorkspace.sharedWorkspace.frontmostApplication.localizedName);
const turn = () => { $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.001)); delay(0.02); };
function run([pictures]) {
  const app = Application.currentApplication();
  app.includeStandardAdditions = true;
  const events = Application('System Events');
  let was, count = 0;
  const watch = () => { turn(); const now = front(); if (now !== was) say(`in front: ${now}`); was = now; };
  const dialogs = () => windows().filter((window) => window.kCGWindowOwnerName === 'UserNotificationCenter');
  for (;;) {
    watch();
    const [dialog] = dialogs();
    if (!dialog) continue;
    count += 1;
    say(`dialog ${count} is there, pid ${dialog.kCGWindowOwnerPID}, layer ${dialog.kCGWindowLayer}, ${JSON.stringify(dialog.kCGWindowBounds)}, in front: ${front()}`);
    if (count <= 4) app.doShellScript(`screencapture -x '${pictures}/dialog-${count}.png'`);
    try {
      const [window] = events.processes.byName('UserNotificationCenter').windows();
      say(`it says ${JSON.stringify(window.staticTexts().map((text) => text.value()))}, buttons ${JSON.stringify(window.buttons().map((button) => button.name()))}`);
    } catch (error) { say(`cannot read it: ${error}`); }
    const stays = Number(app.doShellScript('cat /tmp/stays 2>/dev/null || echo 2000'));
    const end = Date.now() + stays;
    while (Date.now() < end) watch();
    try {
      const [window] = events.processes.byName('UserNotificationCenter').windows();
      const buttons = window.buttons();
      const ignore = buttons.find((button) => /ignore|cancel|ok/i.test(button.name() ?? '')) ?? buttons[0];
      say(`presses ${ignore.name()}`);
      ignore.actions.byName('AXPress').perform();
    } catch (error) { say(`cannot answer it: ${error}`); }
    const gone = Date.now() + 3000;
    while (dialogs().length && Date.now() < gone) watch();
    say(dialogs().length ? 'it is still there' : 'it is gone');
  }
}
