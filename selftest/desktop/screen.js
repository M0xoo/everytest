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
    // macOS shows the menu of a button (level 101) for a moment even if its app is hidden.
    const shown = windows.filter((window) => window.kCGWindowLayer !== 101).map((window) => window.kCGWindowOwnerName);
    const now = `SEEN ${JSON.stringify([...new Set(shown)])}`;
    if (now !== before) $.NSFileHandle.fileHandleWithStandardOutput.writeData($(`${now}\n`).dataUsingEncoding(4));
    before = now;
    delay(0.02);
  }
}
