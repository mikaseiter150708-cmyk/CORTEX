// Print the CGWindowID of the largest normal window whose owner name matches argv[1].
// Used for `screencapture -l <id>` without bringing the window to the front (08 §8.5 smoke test).
// Looks at all windows, so a window on another Space or behind others is still found; the
// menu-bar strips the app owns are smaller and lose to the main window.
import CoreGraphics
import Foundation
let owner = CommandLine.arguments.dropFirst().first ?? "cortex-app"
// `--visible` limits the search to windows on screen now
let visibleOnly = CommandLine.arguments.contains("--visible")
let all = CGWindowListCopyWindowInfo(visibleOnly ? [.optionOnScreenOnly, .excludeDesktopElements] : [.optionAll, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
var best: (id: Int, area: Double)? = nil
for w in all {
    guard let o = w[kCGWindowOwnerName as String] as? String, o == owner,
          let layer = w[kCGWindowLayer as String] as? Int, layer == 0,
          let id = w[kCGWindowNumber as String] as? Int,
          let b = w[kCGWindowBounds as String] as? [String: Double],
          let wd = b["Width"], let ht = b["Height"] else { continue }
    if best == nil || wd * ht > best!.area { best = (id, wd * ht) }
}
if let b = best { print(b.id); exit(0) }
exit(1)
