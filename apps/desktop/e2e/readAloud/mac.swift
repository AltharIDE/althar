// What macOS gives a screen reader of a program's windows, a line of JSON for each thing in them: asked as VoiceOver asks, by the
// accessibility API, so it is what the system passed on and not what the program meant to say.
//
//   swift mac.swift <process id>
import ApplicationServices
import Foundation

func value(_ element: AXUIElement, _ name: String) -> AnyObject? {
  var found: CFTypeRef?
  return AXUIElementCopyAttributeValue(element, name as CFString, &found) == .success ? found : nil
}

func read(_ element: AXUIElement, _ depth: Int) {
  let role = value(element, "AXRole") as? String ?? ""
  let names = ["AXTitle", "AXDescription", "AXValue"].compactMap { value(element, $0) as? String }
  var said: [String: Any] = ["role": role, "names": names.filter { !$0.isEmpty }]
  if role == "AXHeading" { said["level"] = value(element, "AXValue") as? NSNumber }
  said["expanded"] = value(element, "AXExpanded") as? Bool
  said["opens"] = value(element, "AXHasPopup") as? Bool == true ? value(element, "AXPopupValue") as? String ?? "unnamed" : nil
  said["current"] = value(element, "AXARIACurrent") as? String
  if let line = try? JSONSerialization.data(withJSONObject: said, options: .sortedKeys) {
    print(String(decoding: line, as: UTF8.self))
  }
  // A tree that holds itself would never end.
  if depth < 100 { for child in value(element, "AXChildren") as? [AXUIElement] ?? [] { read(child, depth + 1) } }
}

guard CommandLine.arguments.count > 1, let process = pid_t(CommandLine.arguments[1]) else { fatalError("which process?") }
guard AXIsProcessTrusted() else {
  FileHandle.standardError.write(Data("This program may not read others' windows: System Settings, Privacy & Security, Accessibility.\n".utf8))
  exit(2)
}
let app = AXUIElementCreateApplication(process)
for window in value(app, "AXWindows") as? [AXUIElement] ?? [] { read(window, 0) }
