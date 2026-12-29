// Somebody else at this Mac, who does not know of EveryTest: writes in a window of their own, and notes what changes around it.
import AppKit

final class Bystander: NSObject, NSApplicationDelegate {
    let window = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 400, height: 200), styleMask: [.titled], backing: .buffered, defer: false)
    let text = NSTextView(frame: NSRect(x: 0, y: 0, width: 400, height: 200))
    let isWatching = CommandLine.arguments[1] == "watch"
    var before = ""

    func applicationDidFinishLaunching(_: Notification) {
        text.isAutomaticSpellingCorrectionEnabled = false
        text.isAutomaticTextReplacementEnabled = false
        window.contentView = text
        takeFront()
        guard isWatching else {
            Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { _ in exit(0) }
            return
        }
        Timer.scheduledTimer(withTimeInterval: 0.02, repeats: true) { _ in self.look() }
        Thread.detachNewThread {
            while readLine() != nil { DispatchQueue.main.async { self.takeFront() } }
            exit(0)
        }
    }

    func takeFront() {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(text)
    }

    func look() {
        let front = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
        let mouse = NSEvent.mouseLocation
        let running = NSRunningApplication.runningApplications(withBundleIdentifier: "dev.everytest.notes").count
        let now = "\"front\":\(front),\"mouse\":[\(mouse.x),\(mouse.y)],\"running\":\(running),\"text\":\"\(text.string)\""
        if now != before { print("{\"at\":\(Int(Date().timeIntervalSince1970 * 1000)),\(now)}") }
        fflush(stdout)
        before = now
    }
}

switch CommandLine.arguments[1] {
case "move":
    let place = CGEvent(source: nil)!.location
    CGWarpMouseCursorPosition(CGPoint(x: place.x + 40, y: place.y + 40))
case "keys":
    let keys: [(CGKeyCode, String)] = [(0, "a"), (1, "s"), (2, "d"), (3, "f"), (4, "h"), (5, "g"), (6, "z"), (7, "x")]
    var isOver = false
    Thread.detachNewThread {
        while readLine() != nil {}
        isOver = true
    }
    var sent = ""
    while !isOver {
        let (key, letter) = keys[sent.count % keys.count]
        for isDown in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: isDown)!.post(tap: .cghidEventTap) }
        sent += letter
        usleep(50_000)
    }
    print(sent)
default:
    let bystander = Bystander()
    NSApplication.shared.setActivationPolicy(.regular)
    NSApplication.shared.delegate = bystander
    NSApplication.shared.run()
}
