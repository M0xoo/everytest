// Tells which windows are on the screen, from the front, which app has the keyboard, where the mouse is and how many Notes run, whenever
// that changes. For `osascript -l JavaScript`.
ObjC.import('AppKit');
ObjC.import('CoreGraphics');
ObjC.bindFunction('CFMakeCollectable', ['id', ['void *']]);

function run([seconds]) {
  const end = Date.now() + seconds * 1000;
  let before;
  while (Date.now() < end) {
    // Everything on the screen, with the desktop itself: a Mac on which nothing is open still has that.
    const windows = ObjC.deepUnwrap($.CFMakeCollectable($.CGWindowListCopyWindowInfo(1, 0)));
    const shown = windows.map((window) => ({ owner: window.kCGWindowOwnerName, title: window.kCGWindowName, level: window.kCGWindowLayer }));
    const front = ObjC.unwrap($.NSWorkspace.sharedWorkspace.frontmostApplication.localizedName);
    const { x, y } = $.NSEvent.mouseLocation;
    const running = $.NSRunningApplication.runningApplicationsWithBundleIdentifier('dev.everytest.notes').count;
    const seen = { front, mouse: [x, y], running: Number(running), shown };
    const now = JSON.stringify(seen);
    const line = `SEEN ${JSON.stringify({ at: Date.now(), ...seen })}\n`;
    if (now !== before) $.NSFileHandle.fileHandleWithStandardOutput.writeData($(line).dataUsingEncoding(4));
    before = now;
    // What macOS tells of apps only arrives in a run loop.
    $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.001));
    delay(0.02);
  }
}
