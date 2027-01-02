import SwiftUI

struct Note: Identifiable, Hashable {
    let id = UUID()
    let title: String
    let isPinned: Bool
}

@Observable final class Notes {
    var all: [Note] = []
    var isAsking = false
}

@main
final class Delegate: NSObject, NSApplicationDelegate {
    private let notes = Notes()
    private var window: Window?

    static func main() {
        let (app, delegate) = (NSApplication.shared, Delegate())
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        app.run()
    }

    func applicationDidFinishLaunching(_: Notification) {
        let menu = NSMenu()
        let own = NSMenuItem()
        own.submenu = NSMenu(title: "Notes")
        own.submenu?.addItem(withTitle: "Quit Notes", action: #selector(NSApplication.terminate), keyEquivalent: "q")
        let notes = NSMenuItem()
        notes.submenu = NSMenu(title: "Edit")
        notes.submenu?.addItem(withTitle: "Select All", action: #selector(NSText.selectAll), keyEquivalent: "a")
        notes.submenu?.addItem(withTitle: "Delete All…", action: #selector(deleteAll), keyEquivalent: "d")
        [own, notes].forEach(menu.addItem)
        NSApp.mainMenu = menu

        // Tests on a computer that somebody uses keep the window out of their way.
        let isAway = ProcessInfo.processInfo.environment["NOTES_AWAY"] != nil
        let place = NSRect(x: isAway ? -5000 : 200, y: 200, width: 420, height: 480)
        let window = Window(contentRect: place, styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = "Notes"
        window.contentView = NSHostingView(rootView: NotesView(notes: self.notes))
        window.makeKeyAndOrderFront(nil)
        self.window = window
        // As many apps do. What tests them has to keep them from it.
        if ProcessInfo.processInfo.environment["NOTES_COMES_FORWARD"] != nil { NSApp.activate(ignoringOtherApps: true) }
        print("Notes is ready")
        fflush(stdout)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }

    @objc private func deleteAll() { tell("menu Delete All…"); notes.isAsking = true }
}

final class Window: NSWindow {
    override func constrainFrameRect(_ frame: NSRect, to _: NSScreen?) -> NSRect { frame }
}

private extension Binding where Value: Equatable {
    /// Tells each change at once. A window that is drawn again later knows only the last one.
    func telling(_ line: @escaping (Value) -> String) -> Self {
        Self(get: { wrappedValue }, set: { value in
            // A field that gets the focus may be given what it has.
            if value != wrappedValue { tell(line(value)) }
            wrappedValue = value
        })
    }
}

struct NotesView: View {
    @Bindable var notes: Notes
    @State private var title = ""
    @State private var isPinned = false
    @State private var color = "Yellow"
    @State private var size = 12.0

    var body: some View {
        VStack(alignment: .leading) {
            TextField("Title", text: $title.telling { "text of title=\($0)" }).accessibilityIdentifier("title")
            Toggle("Pinned", isOn: $isPinned.telling { "Pinned is \($0)" })
            Picker("Color", selection: $color.telling { "chose \($0)" }) {
                ForEach(["Yellow", "Blue", "Green"], id: \.self) { Text($0) }
            }
            Slider(value: $size.telling { "value of size=\(Int($0))" }, in: 8 ... 24, step: 1) { Text("Size") }
            HStack {
                Button("Add") {
                    tell("clicked Add")
                    notes.all.append(Note(title: title, isPinned: isPinned))
                    title = ""
                }
                .disabled(title.isEmpty)
                Button("Crash") { fatalError("out of paper") }
            }
            Text("\(notes.all.count) notes, \(color.lowercased()), size \(Int(size))").accessibilityIdentifier("summary")
            if notes.isAsking {
                HStack {
                    Text("Delete all notes?")
                    Button("Delete") { tell("clicked Delete"); notes.all = []; notes.isAsking = false }
                    Button("Cancel") { tell("clicked Cancel"); notes.isAsking = false }
                }
            }
            ScrollView {
                VStack(alignment: .leading) {
                    ForEach(notes.all) { Text($0.isPinned ? "📌 \($0.title)" : $0.title) }
                    ForEach(1 ..< 40) { Text("Idea \($0)") }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding()
    }
}
