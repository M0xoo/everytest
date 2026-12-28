// Tells which windows are on the screen, from the front, whenever that changes. For `osascript -l JavaScript`.
ObjC.import('CoreGraphics');
ObjC.import('Foundation');
ObjC.bindFunction('CFMakeCollectable', ['id', ['void *']]);

function run([seconds]) {
  const end = Date.now() + seconds * 1000;
  let before;
  while (Date.now() < end) {
    // Everything on the screen, with the desktop itself: a Mac on which nothing is open still has that.
    const windows = ObjC.deepUnwrap($.CFMakeCollectable($.CGWindowListCopyWindowInfo(1, 0)));
    const shown = windows.map((window) => ({ owner: window.kCGWindowOwnerName, title: window.kCGWindowName, level: window.kCGWindowLayer }));
    const now = JSON.stringify(shown);
    const line = `SEEN ${JSON.stringify({ at: Date.now(), shown })}\n`;
    if (now !== before) $.NSFileHandle.fileHandleWithStandardOutput.writeData($(line).dataUsingEncoding(4));
    before = now;
    delay(0.02);
  }
}
