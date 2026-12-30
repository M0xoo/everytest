import SwiftUI

/// Tells whoever watches from outside what was done to the app. In a simulator this is a file of the Mac.
func note(_ line: String) {
    guard let file = fopen("/tmp/bench-shopping", "a") else { return }
    fputs(line + "\n", file)
    fclose(file)
}

@main
struct Shopping: App {
    var body: some Scene {
        WindowGroup { ShoppingList() }
    }
}

struct ShoppingList: View {
    private static let file = URL.documentsDirectory.appending(path: "items")
    @State private var items: [String] = []
    @State private var item = ""
    @State private var isUrgent = false
    @State private var ideas: [Int] = []

    var body: some View {
        NavigationStack(path: $ideas) {
            List {
                Section {
                    TextField("What to buy", text: $item).autocorrectionDisabled()
                    Button(isUrgent ? "Not urgent" : "Urgent") { isUrgent.toggle() }
                    Button("Add") { add() }.disabled(item.isEmpty)
                }
                Section("Items") {
                    ForEach(items, id: \.self) { Text($0) }
                }
                Section("More") {
                    ForEach(1..<30) { number in
                        Button("Idea \(number)") {
                            note("opened idea \(number)")
                            ideas.append(number)
                        }
                    }
                }
            }
            .navigationTitle("Shopping")
            .navigationDestination(for: Int.self) { number in
                VStack {
                    Text("About idea \(number)")
                    Button("Done") {
                        note("closed idea \(number)")
                        ideas.removeLast()
                    }
                }
            }
        }
        .task {
            guard let stored = try? String(contentsOf: Self.file, encoding: .utf8) else { return }
            items = stored.split(separator: "\n").map(String.init)
            note("began with \(items.joined(separator: ", "))")
        }
    }

    private func add() {
        items.append(isUrgent ? "\(item)!" : item)
        item = ""
        try? FileManager.default.createDirectory(at: .documentsDirectory, withIntermediateDirectories: true)
        try? items.joined(separator: "\n").write(to: Self.file, atomically: true, encoding: .utf8)
        note("stored \(items.joined(separator: ", "))")
    }
}
