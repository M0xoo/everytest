// Tells which windows are on the screen, from the front, whenever that changes. For `osascript -l JavaScript`.
ObjC.import('CoreGraphics');
ObjC.import('Foundation');
ObjC.bindFunction('CFMakeCollectable', ['id', ['void *']]);

function run([seconds]) {
  const end = Date.now() + seconds * 1000;
  let before;
  while (Date.now() < end) {
    // The windows on the screen, without the desktop itself.
    const windows = ObjC.deepUnwrap($.CFMakeCollectable($.CGWindowListCopyWindowInfo(1 | 16, 0)));
    const shown = windows.filter((window) => window.kCGWindowLayer === 0).map((window) => window.kCGWindowOwnerName);
    const now = `SEEN ${JSON.stringify([...new Set(shown)])}`;
    if (now !== before) $.NSFileHandle.fileHandleWithStandardOutput.writeData($(`${now}\n`).dataUsingEncoding(4));
    before = now;
    delay(0.02);
  }
}
