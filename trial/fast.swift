// Presses the last button of every dialog of UserNotificationCenter at once, and tells how long another app was in front.
import AppKit
import ApplicationServices
setbuf(stdout, nil)
func now() -> Double { Date().timeIntervalSince1970 * 1000 }
func ask(_ element: AXUIElement, _ name: String) -> AnyObject? {
  var value: AnyObject?
  return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}
var was = "", lost = 0.0, pressed = 0.0
let end = now() + Double(CommandLine.arguments[1])! * 1000
while now() < end {
  RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.002))
  let front = NSWorkspace.shared.frontmostApplication?.localizedName ?? ""
  if front != was {
    if front == "UserNotificationCenter" { lost = now() } else if was == "UserNotificationCenter" { print("FAST front lost for \(Int(now() - lost)) ms") }
    was = front
  }
  guard now() - pressed > 100, let app = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.UserNotificationCenter").first else { continue }
  let center = AXUIElementCreateApplication(app.processIdentifier)
  AXUIElementSetMessagingTimeout(center, 0.2)
  for window in ask(center, "AXWindows") as? [AXUIElement] ?? [] {
    let buttons = (ask(window, "AXChildren") as? [AXUIElement] ?? []).filter { ask($0, "AXRole") as? String == "AXButton" }
    let cancel = ask(window, "AXCancelButton").map { ask($0 as! AXUIElement, "AXTitle") as? String ?? "-" }
    guard let ignore = buttons.first(where: { ask($0, "AXTitle") as? String == "Ignore" }) else { continue }
    let answer = AXUIElementPerformAction(ignore, "AXPress" as CFString)
    pressed = now()
    print("FAST pressed (\(answer.rawValue)), front \(was), \(Int(lost > 0 ? now() - lost : -1)) ms after it was lost; its cancel button: \(cancel ?? "none"); identifiers \(buttons.map { ask($0, "AXIdentifier") as? String ?? "-" })")
  }
}
