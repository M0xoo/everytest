import Foundation

private let file: URL? = ProcessInfo.processInfo.environment["EFFECTS"].flatMap {
    $0.isEmpty ? nil : URL(filePath: $0).appending(path: "\(UUID().uuidString).log")
}

/// Writes down what happens in an app, for comparisons that do not trust what a tool says it did: only where EFFECTS names a folder.
/// Lines with a = say where something is by now. Of those that follow each other only the last one counts.
func tell(_ line: String) {
    guard let file else { return }
    if !FileManager.default.fileExists(atPath: file.path) { FileManager.default.createFile(atPath: file.path, contents: nil) }
    guard let log = try? FileHandle(forWritingTo: file) else { return }
    defer { try? log.close() }
    _ = try? log.seekToEnd()
    try? log.write(contentsOf: Data("\(line)\n".utf8))
}
