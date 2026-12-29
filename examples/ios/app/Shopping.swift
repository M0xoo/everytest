import CoreLocation
import SwiftUI

/// What reaches the app and when, by the clock that the Mac has too. Not to be merged.
enum Diary {
    static let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("diary")
    static let queue = DispatchQueue(label: "diary")
    static var frames = 0
    static var link: CADisplayLink?

    static func note(_ what: String) {
        let line = "\(ProcessInfo.processInfo.systemUptime) \(what)\n"
        queue.async {
            if let file = try? FileHandle(forWritingTo: path) {
                file.seekToEndOfFile()
                file.write(line.data(using: .utf8)!)
                file.closeFile()
            } else {
                try? line.write(to: path, atomically: false, encoding: .utf8)
            }
        }
    }

    static func begin() {
        try? FileManager.default.createDirectory(at: path.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: path)
        note("begins")
        let old = class_getInstanceMethod(UIWindow.self, #selector(UIWindow.sendEvent(_:)))!
        method_exchangeImplementations(old, class_getInstanceMethod(UIWindow.self, #selector(UIWindow.noted(_:)))!)
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: nil) { _ in
            note("active")
            link = CADisplayLink(target: Ticker.shared, selector: #selector(Ticker.tick))
            link?.add(to: .main, forMode: .common)
        }
    }
}

final class Ticker: NSObject {
    static let shared = Ticker()
    @objc func tick() {
        Diary.frames += 1
        Diary.note("frame \(Diary.frames)")
        if Diary.frames == 60 { Diary.link?.invalidate() }
    }
}

extension UIWindow {
    @objc func noted(_ event: UIEvent) {
        for touch in event.allTouches ?? [] where touch.phase == .began || touch.phase == .ended || touch.phase == .cancelled {
            Diary.note("touch \(touch.phase.rawValue) made \(touch.timestamp) on \(touch.view.map { String(describing: type(of: $0)) } ?? "nothing")")
        }
        noted(event)
        for touch in event.allTouches ?? [] where touch.phase == .began || touch.phase == .ended || touch.phase == .cancelled {
            let place = touch.location(in: nil)
            let known = (touch.gestureRecognizers ?? []).map { "\(type(of: $0)):\($0.state.rawValue)\($0.isEnabled ? "" : " off")" }
            Diary.note("gestures \(touch.phase.rawValue) at \(Int(place.x)),\(Int(place.y)) \(known.joined(separator: " "))")
        }
    }
}

@main
struct Shopping: App {
    init() { Diary.begin() }

    var body: some Scene {
        WindowGroup { ShoppingList() }
    }
}

struct ShoppingList: View {
    @AppStorage("items") private var stored = ""
    @State private var item = ""
    @State private var isUrgent = false
    @State private var opened = ""
    @State private var location = CLLocationManager()

    private var items: [String] { stored.split(separator: "\n").map(String.init) }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    TextField("What to buy", text: $item)
                    Toggle("Urgent", isOn: $isUrgent).onChange(of: isUrgent) { Diary.note("switched") }
                    Button("Press") { Diary.note("pressed") }
                    Button("Add") {
                        stored += (isUrgent ? "\(item)!" : item) + "\n"
                        item = ""
                    }
                    .disabled(item.isEmpty)
                }
                Section("Items") {
                    ForEach(items, id: \.self) { Text($0) }
                }
                Section("More") {
                    if !opened.isEmpty { Text("Opened \(opened)") }
                    Button("Shops nearby") { location.requestWhenInUseAuthorization() }
                    ForEach(1..<30) { Text("Idea \($0)") }
                    TextField("Another idea", text: .constant("")).accessibilityIdentifier("idea")
                    Button("Crash") { fatalError("out of milk") }
                }
            }
            .navigationTitle("Shopping")
        }
        .onOpenURL { opened = $0.host() ?? "" }
    }
}
