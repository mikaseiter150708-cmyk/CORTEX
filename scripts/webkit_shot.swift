// Render a page in an off-screen WKWebView (the engine of the Tauri window) and save a PNG.
// Nothing appears on screen and no app takes focus. Usage:
//   swift scripts/webkit_shot.swift <url> <width> <height> <out.png>
import AppKit
import WebKit

let args = CommandLine.arguments
guard args.count == 5, let url = URL(string: args[1]), let w = Double(args[2]), let h = Double(args[3]) else {
    FileHandle.standardError.write("usage: webkit_shot.swift <url> <width> <height> <out.png>\n".data(using: .utf8)!)
    exit(2)
}
let out = URL(fileURLWithPath: args[4])

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)

final class Shooter: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let window: NSWindow
    init(width: Double, height: Double) {
        let frame = NSRect(x: 0, y: 0, width: width, height: height)
        view = WKWebView(frame: frame, configuration: WKWebViewConfiguration())
        // a borderless window placed far off screen and never ordered front
        window = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: width, height: height),
                          styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = view
        window.appearance = NSAppearance(named: .darkAqua)
        super.init()
        view.navigationDelegate = self
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // give the app time to fetch data and lay out, then snapshot the whole view
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
            let cfg = WKSnapshotConfiguration()
            cfg.afterScreenUpdates = true
            webView.takeSnapshot(with: cfg) { image, error in
                guard let image, let tiff = image.tiffRepresentation,
                      let rep = NSBitmapImageRep(data: tiff),
                      let png = rep.representation(using: .png, properties: [:]) else {
                    FileHandle.standardError.write("snapshot failed: \(String(describing: error))\n".data(using: .utf8)!)
                    exit(1)
                }
                try? png.write(to: out)
                print(out.path)
                exit(0)
            }
        }
    }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { exit(1) }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { exit(1) }
}

let shooter = Shooter(width: w, height: h)
shooter.view.load(URLRequest(url: url))
DispatchQueue.main.asyncAfter(deadline: .now() + 40) { exit(3) }
app.run()
