// Drives the window of a running CORTEX.app through the accessibility interface (no window comes to
// the front, no keystroke goes to another app): the release app's own window in the tests of the
// unsigned build (D-109) and in the acceptance run. Elements are found by their DOM id, title,
// description or text.
//
//   swiftc -O scripts/ax_drive.swift -o target/ax_drive
//   target/ax_drive <pid> texts                       every text the window shows, one per line
//   target/ax_drive <pid> wait <text> <seconds>       until a text with <text> shows (exit 1 if not)
//   target/ax_drive <pid> set <id-or-label> <value>   the value of a text field
//   target/ax_drive <pid> press <id-or-title>         presses a button (or link, radio, switch)
//   target/ax_drive <pid> window                       the window's number (for screencapture -l)
import ApplicationServices
import Foundation

let args = CommandLine.arguments
guard args.count >= 3, let pid = pid_t(args[1]) else {
    FileHandle.standardError.write("usage: ax_drive <pid> texts|wait|set|press|window …\n".data(using: .utf8)!)
    exit(2)
}
let app = AXUIElementCreateApplication(pid)

func attr(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}
func str(_ e: AXUIElement, _ name: String) -> String {
    (attr(e, name) as? String) ?? ""
}
func children(_ e: AXUIElement) -> [AXUIElement] {
    (attr(e, kAXChildrenAttribute) as? [AXUIElement]) ?? []
}
func windows() -> [AXUIElement] {
    (attr(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []
}
/// Every element under the app's windows, depth first.
func walk(_ visit: (AXUIElement) -> Bool) {
    var stack = windows().reversed().map { $0 }
    var seen = 0
    while let e = stack.popLast() {
        seen += 1
        if seen > 60000 { return }
        if visit(e) { return }
        stack.append(contentsOf: children(e).reversed())
    }
}
func names(_ e: AXUIElement) -> [String] {
    ["AXDOMIdentifier", kAXTitleAttribute, kAXDescriptionAttribute, "AXPlaceholderValue", kAXValueAttribute]
        .map { str(e, $0) }.filter { !$0.isEmpty }
}
func texts() -> [String] {
    var out: [String] = []
    walk { e in
        let role = str(e, kAXRoleAttribute)
        if role == "AXStaticText" || role == "AXHeading" || role == "AXButton" {
            let t = [str(e, kAXValueAttribute), str(e, kAXTitleAttribute), str(e, kAXDescriptionAttribute)]
                .first { !$0.isEmpty } ?? ""
            if !t.isEmpty { out.append(t) }
        }
        return false
    }
    return out
}
/// `=Title` matches exactly; anything else matches a part of an id, title, description or value.
func find(_ key: String, roles: Set<String>) -> AXUIElement? {
    var hit: AXUIElement?
    let exact = key.hasPrefix("=")
    let k = exact ? String(key.dropFirst()) : key
    walk { e in
        if roles.contains(str(e, kAXRoleAttribute)), names(e).contains(where: { $0 == k || (!exact && $0.contains(k)) }) {
            hit = e
            return true
        }
        return false
    }
    return hit
}

switch args[2] {
case "texts":
    for t in texts() { print(t) }
case "wait":
    let want = args[3]
    let until = Date().addingTimeInterval(Double(args.count > 4 ? args[4] : "20") ?? 20)
    while Date() < until {
        if texts().contains(where: { $0.contains(want) }) { print("seen: \(want)"); exit(0) }
        Thread.sleep(forTimeInterval: 0.25)
    }
    print("not seen: \(want)")
    exit(1)
case "set":
    guard let e = find(args[3], roles: ["AXTextField", "AXSecureTextField", "AXTextArea", "AXComboBox", "AXSearchField"]) else {
        print("no field \(args[3])"); exit(1)
    }
    AXUIElementSetAttributeValue(e, kAXFocusedAttribute as CFString, kCFBooleanTrue)
    let r = AXUIElementSetAttributeValue(e, kAXValueAttribute as CFString, args[4] as CFString)
    print(r == .success ? "set \(args[3])" : "could not set \(args[3]): \(r.rawValue)")
    exit(r == .success ? 0 : 1)
case "press":
    guard let e = find(args[3], roles: ["AXButton", "AXLink", "AXRadioButton", "AXCheckBox", "AXMenuItem", "AXPopUpButton"]) else {
        print("no button \(args[3])"); exit(1)
    }
    let r = AXUIElementPerformAction(e, kAXPressAction as CFString)
    print(r == .success ? "pressed \(args[3])" : "could not press \(args[3]): \(r.rawValue)")
    exit(r == .success ? 0 : 1)
case "menu":
    // a menu item of the app's own menu bar, by its title (no focus needed)
    guard let bar = attr(app, kAXMenuBarAttribute) else { print("no menu bar"); exit(1) }
    var stack: [AXUIElement] = [bar as! AXUIElement]
    while let e = stack.popLast() {
        if str(e, kAXRoleAttribute) == "AXMenuItem" && str(e, kAXTitleAttribute) == args[3] {
            let r = AXUIElementPerformAction(e, kAXPressAction as CFString)
            print(r == .success ? "chose \(args[3])" : "could not choose \(args[3]): \(r.rawValue)")
            exit(r == .success ? 0 : 1)
        }
        stack.append(contentsOf: children(e))
    }
    print("no menu item \(args[3])"); exit(1)
case "window":
    // the window number of the app's first on-screen window (CGWindowList, no focus taken)
    let list = (CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]]) ?? []
    let mine = list.filter { ($0[kCGWindowOwnerPID as String] as? pid_t) == pid && ($0[kCGWindowLayer as String] as? Int) == 0
        && ((($0[kCGWindowBounds as String] as? [String: Double])?["Height"] ?? 0) > 200) }
        .sorted { (($0[kCGWindowBounds as String] as? [String: Double])?["Width"] ?? 0) > (($1[kCGWindowBounds as String] as? [String: Double])?["Width"] ?? 0) }
    if let w = mine.first?[kCGWindowNumber as String] as? Int { print(w) } else { exit(1) }
default:
    exit(2)
}
