import AVFoundation
import CoreLocation
import Photos
import SwiftUI

@main
struct Shopping: App {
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
    @State private var pictures = ""

    private var items: [String] { stored.split(separator: "\n").map(String.init) }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    TextField("What to buy", text: $item)
                    Toggle("Urgent", isOn: $isUrgent)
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
                    Button("Keep a receipt") { Task { await keepReceipt() } }
                    if !pictures.isEmpty { Text(pictures) }
                    ForEach(1..<30) { Text("Idea \($0)") }
                    TextField("Another idea", text: .constant("")).accessibilityIdentifier("idea")
                    Button("Crash") { fatalError("out of milk") }
                }
            }
            .navigationTitle("Shopping")
        }
        .onOpenURL { opened = $0.host() ?? "" }
    }

    private func keepReceipt() async {
        let camera = await AVCaptureDevice.requestAccess(for: .video)
        let photos = await PHPhotoLibrary.requestAuthorization(for: .readWrite) == .authorized
        pictures = "Camera \(camera ? "yes" : "no"), photos \(photos ? "yes" : "no")"
    }
}
