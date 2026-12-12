// Is the app's window actually seen? (spec/20_wenig_ram.md §2: the "window open" budgets are for a
// visible window.) A window that other windows cover completely is hidden for the page — macOS tells
// WebKit so, the render loop stands and after 5 s the page lets go of its targets — so a measurement
// taken then is the "hidden" state, whatever the scenario is called.
//
//   swift scripts/window_seen.swift [owner name, default cortex-app]
//
// Prints one JSON object: {"onscreen": bool, "covered": 0…1, "scale": backing scale of its display}.
// Only the app's own window is named; of other windows nothing but their rectangles is looked at.
import AppKit
import CoreGraphics
import Foundation
let owner = CommandLine.arguments.dropFirst().first ?? "cortex-app"
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
func rect(_ w: [String: Any]) -> CGRect? {
    guard let b = w[kCGWindowBounds as String] as? [String: Double],
          let x = b["X"], let y = b["Y"], let wd = b["Width"], let ht = b["Height"] else { return nil }
    return CGRect(x: x, y: y, width: wd, height: ht)
}
var above: [CGRect] = []
var mine: CGRect? = nil
for w in all { // front to back
    guard let r = rect(w), let layer = w[kCGWindowLayer as String] as? Int else { continue }
    let name = w[kCGWindowOwnerName as String] as? String ?? ""
    if name == owner && layer == 0 && r.width * r.height > 200 * 200 { mine = r; break }
    let alpha = w[kCGWindowAlpha as String] as? Double ?? 1
    // normal windows only: the menu bar, the Dock and overlays do not hide a window from WebKit
    if layer == 0 && alpha > 0.99 { above.append(r) }
}
guard let m = mine else { print("{\"onscreen\": false, \"covered\": 1, \"scale\": 0}"); exit(0) }
var hit = 0
let nx = 48, ny = 30
for i in 0..<nx { for j in 0..<ny {
    let p = CGPoint(x: m.minX + (Double(i) + 0.5) * m.width / Double(nx), y: m.minY + (Double(j) + 0.5) * m.height / Double(ny))
    if above.contains(where: { $0.contains(p) }) { hit += 1 }
} }
// the display the window's centre is on (CG and AppKit differ in the direction of y)
let main = NSScreen.screens.first?.frame.height ?? 0
let c = CGPoint(x: m.midX, y: main - m.midY)
let scale = NSScreen.screens.first(where: { $0.frame.contains(c) })?.backingScaleFactor ?? 0
print("{\"onscreen\": true, \"covered\": \(Double(hit) / Double(nx * ny)), \"scale\": \(scale)}")
