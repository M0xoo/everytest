import CoreGraphics
let session = CGSessionCopyCurrentDictionary() as? [String: Any] ?? [:]
print("display asleep: \(CGDisplayIsAsleep(CGMainDisplayID())), locked: \(session["CGSSessionScreenIsLocked"] ?? "no")")
