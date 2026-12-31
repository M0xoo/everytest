import AppKit
import WebKit

/// One of each thing that desktop apps have, for the tests in `workbench.spec.ts`.
@main
final class Workbench: NSObject, NSApplicationDelegate {
    private let shelf = Shelf()
    private let folders = Folders()
    private let status = Status(labelWithString: "Ready")
    private var windows: [NSWindow] = []

    static func main() {
        let (app, delegate) = (NSApplication.shared, Workbench())
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        app.run()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }

    func applicationDidFinishLaunching(_: Notification) {
        let menu = NSMenu()
        for (title, items) in [
            ("Workbench", [("Quit Workbench", #selector(NSApplication.terminate), "q")]),
            ("File", [("New Window", #selector(newWindow), "n"), ("Open…", #selector(open), "o"), ("Save…", #selector(save), "s")]),
            ("Edit", [
                ("Cut", #selector(NSText.cut), "x"), ("Copy", #selector(NSText.copy(_:)), "c"),
                ("Paste", #selector(NSText.paste), "v"), ("Select All", #selector(NSText.selectAll), "a"),
            ]),
        ] {
            let item = NSMenuItem()
            item.submenu = NSMenu(title: title)
            items.forEach { item.submenu?.addItem(withTitle: $0.0, action: $0.1, keyEquivalent: $0.2) }
            menu.addItem(item)
        }
        NSApp.mainMenu = menu

        status.setAccessibilityIdentifier("status")
        shelf.say = { [status] in status.stringValue = $0 }
        folders.say = shelf.say
        let field = NSTextField(string: "")
        field.placeholderString = "Copy from here"
        let other = NSTextField(string: "")
        other.placeholderString = "Paste here"
        let (customer, password) = (NSTextField(string: ""), NSSecureTextField(string: ""))
        customer.placeholderString = "Customer"
        password.placeholderString = "Password"
        [customer, password].forEach { $0.isEnabled = false }
        let web = WKWebView()
        web.loadHTMLString(page, baseURL: nil)
        let (table, tree) = (shelf.view(), folders.view())
        let (source, target) = (Card(text: "Card"), Tray(say: shelf.say))
        let sizes: [(NSView, CGFloat)] = [(table, 110), (tree, 90), (web, 170), (source, 30), (target, 40)]
        sizes.forEach { $0.0.heightAnchor.constraint(equalToConstant: $0.1).isActive = true }
        let stack = NSStackView(views: [
            NSStackView(views: [
                button("Ask", #selector(ask)), button("Warn", #selector(warn)), button("New window", #selector(newWindow)),
                button("Open…", #selector(open)), button("Save…", #selector(save)),
            ]),
            status, NSStackView(views: [field, other, customer, password]), table, tree, source, target, web,
        ])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
        [table, tree, source, target, web].forEach { $0.widthAnchor.constraint(equalToConstant: 480).isActive = true }
        show("Workbench", stack)
        print("Workbench is ready")
        fflush(stdout)
    }

    private func button(_ title: String, _ action: Selector) -> NSButton { NSButton(title: title, target: self, action: action) }

    private func show(_ title: String, _ view: NSView) {
        let window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable, .miniaturizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.title = title
        window.contentView = view
        window.center()
        window.makeKeyAndOrderFront(nil)
        windows.append(window)
    }

    @objc private func newWindow() {
        let field = NSTextField(string: "")
        field.placeholderString = "Second title"
        let done = NSButton(title: "Ask", target: self, action: #selector(answerSecond))
        show("Second", NSStackView(views: [field, done]))
    }

    @objc private func answerSecond() { status.stringValue = "The second window asked" }

    @objc private func ask() {
        let alert = NSAlert()
        alert.messageText = "Empty the bench?"
        alert.addButton(withTitle: "Empty")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: windows[0]) { [status] in
            status.stringValue = $0 == .alertFirstButtonReturn ? "Emptied" : "Kept"
        }
    }

    @objc private func warn() {
        let alert = NSAlert()
        alert.messageText = "The glue is wet"
        alert.addButton(withTitle: "Understood")
        alert.runModal()
        status.stringValue = "Warned"
    }

    @objc private func open() {
        let panel = NSOpenPanel()
        panel.beginSheetModal(for: windows[0]) { [status] _ in
            let text = panel.url.flatMap { try? String(contentsOf: $0, encoding: .utf8) }
            status.stringValue = text.map { "Read \($0)" } ?? "Read nothing"
        }
    }

    @objc private func save() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "bench.txt"
        panel.beginSheetModal(for: windows[0]) { [status] _ in
            guard let url = panel.url, (try? "planks".write(to: url, atomically: true, encoding: .utf8)) != nil else { return }
            status.stringValue = "Saved \(url.lastPathComponent)"
        }
    }
}

final class Status: NSTextField {
    override var stringValue: String { didSet { tell("status says \(stringValue)") } }
}

final class Shelf: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    private var tools = (1 ... 200).map { ("Tool \($0)", "\(($0 * 37) % 200)") }
    private let table = NSTableView()
    var say: (String) -> Void = { _ in }

    func view() -> NSView {
        for name in ["Name", "Weight"] {
            let column = NSTableColumn(identifier: .init(name))
            column.title = name
            column.width = 200
            column.sortDescriptorPrototype = NSSortDescriptor(key: name, ascending: true)
            table.addTableColumn(column)
        }
        table.dataSource = self
        table.delegate = self
        table.setAccessibilityIdentifier("tools")
        table.target = self
        table.doubleAction = #selector(opened)
        table.menu = NSMenu()
        table.menu?.addItem(withTitle: "Lend out", action: #selector(lend), keyEquivalent: "").target = self
        return scrolling(table)
    }

    @objc private func lend() { say("Lent out \(tools[max(table.clickedRow, 0)].0)") }
    @objc private func opened() { say("Opened \(tools[table.clickedRow].0)") }

    func numberOfRows(in _: NSTableView) -> Int { tools.count }

    func tableView(_: NSTableView, viewFor column: NSTableColumn?, row: Int) -> NSView? {
        NSTextField(labelWithString: column?.title == "Name" ? tools[row].0 : tools[row].1)
    }

    func tableView(_: NSTableView, sortDescriptorsDidChange _: [NSSortDescriptor]) {
        guard let order = table.sortDescriptors.first else { return }
        tools.sort { one, other in
            let isBefore = order.key == "Name" ? one.0 < other.0 : Int(one.1)! < Int(other.1)!
            return order.ascending ? isBefore : !isBefore
        }
        table.reloadData()
    }

    func tableViewSelectionDidChange(_: Notification) {
        if table.selectedRow >= 0 { say("Chose \(tools[table.selectedRow].0)") }
    }
}

final class Folders: NSObject, NSOutlineViewDataSource, NSOutlineViewDelegate {
    private let all = ["Drawers": ["Nails", "Screws"], "Boxes": ["Hinges"]]
    private let tree = NSOutlineView()
    var say: (String) -> Void = { _ in }

    func view() -> NSView {
        let column = NSTableColumn(identifier: .init("Folder"))
        column.width = 300
        tree.addTableColumn(column)
        tree.outlineTableColumn = column
        tree.headerView = nil
        tree.dataSource = self
        tree.delegate = self
        tree.setAccessibilityIdentifier("folders")
        return scrolling(tree)
    }

    private func inside(_ item: Any?) -> [String] { item.map { all[$0 as! String] ?? [] } ?? ["Drawers", "Boxes"] }
    func outlineView(_: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int { inside(item).count }
    func outlineView(_: NSOutlineView, child index: Int, ofItem item: Any?) -> Any { inside(item)[index] }
    func outlineView(_: NSOutlineView, isItemExpandable item: Any) -> Bool { !inside(item).isEmpty }
    func outlineView(_: NSOutlineView, viewFor _: NSTableColumn?, item: Any) -> NSView? { NSTextField(labelWithString: item as! String) }
    func outlineViewSelectionDidChange(_: Notification) { if let item = tree.item(atRow: tree.selectedRow) { say("In \(item)") } }
}

/// Something to drag.
final class Card: NSTextField, NSDraggingSource {
    convenience init(text: String) { self.init(labelWithString: text) }
    func draggingSession(_: NSDraggingSession, sourceOperationMaskFor _: NSDraggingContext) -> NSDragOperation { .copy }

    override func mouseDragged(with event: NSEvent) {
        let item = NSDraggingItem(pasteboardWriter: stringValue as NSString)
        item.setDraggingFrame(bounds, contents: nil)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    override func mouseDown(with _: NSEvent) {}
}

/// Where to drop it.
final class Tray: NSBox {
    private let say: (String) -> Void

    init(say: @escaping (String) -> Void) {
        self.say = say
        super.init(frame: .zero)
        title = "Tray"
        registerForDraggedTypes([.string, .fileURL])
    }

    required init?(coder _: NSCoder) { nil }
    override func draggingEntered(_: NSDraggingInfo) -> NSDragOperation { .copy }

    override func performDragOperation(_ info: NSDraggingInfo) -> Bool {
        let file = NSURL(from: info.draggingPasteboard)?.lastPathComponent
        say("Dropped \(file ?? info.draggingPasteboard.string(forType: .string) ?? "nothing")")
        return true
    }
}

private func scrolling(_ view: NSView) -> NSScrollView {
    let scroller = NSScrollView()
    let name = view.accessibilityIdentifier()
    scroller.contentView.postsBoundsChangedNotifications = true
    NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scroller.contentView, queue: nil) { [weak scroller] _ in
        MainActor.assumeIsolated { tell("place of \(name)=\(Int(scroller?.contentView.bounds.minY ?? 0))") }
    }
    scroller.documentView = view
    scroller.hasVerticalScroller = true
    return scroller
}

private let page = """
<h1>Orders</h1>
<label>Customer <input id="customer" placeholder="Who"></label>
<label><input type="checkbox"> Express</label>
<select aria-label="Color"><option>Red</option><option>Blue</option></select>
<button onclick="said.textContent = 'Ordered for ' + customer.value">Order</button>
<p id="said" role="status">Nothing yet</p>
<a href="#more" onclick="said.textContent = 'More'">More</a>
"""
