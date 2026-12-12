// Memory probe of the page (spec/20_wenig_ram.md, docs/RAM.md "The WebContent process, second round"):
// the page in a WKWebView (the engine of the Tauri window) in a borderless window far off screen. The
// window is ordered in but never activated, and WebKit's occlusion detection is off, so the page counts
// as visible and draws at the display's rate without appearing anywhere or taking the focus — usable
// while the person works on another desktop, where the app's own window is hidden for its page.
//
//   swiftc -O scripts/webkit_probe.swift -o target/webkit_probe
//   mkfifo target/probe.cmd
//   INJECT_JS=file.js target/webkit_probe <url> 1440 900 target/probe.cmd   (prints "pids <WebContent> <GPU>")
//
// Commands, one per line written to the FIFO:
//   pid            WebContent and GPU process ids (then: footprint -v <pid>)
//   layers <file>  the CALayer tree: every layer, which element it is, its frame and whether it has contents
//   tree <file>    WebKit's own text of the layer tree (_caLayerTreeAsText)
//   js <code>      run code in the page (callAsyncJavaScript: `return` a value, top-level await allowed)
//   hide / show    order the window out / in (the page becomes hidden / visible)
//   quit
// INJECT_JS: a script run at document start (e.g. to hold the quality governor at one level).
import AppKit
import WebKit
import IOSurface

let args = CommandLine.arguments
let url = URL(string: args[1])!
let w = Double(args[2])!, h = Double(args[3])!
let fifo = args[4]

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)

func out(_ s: String) { print(s); fflush(stdout) }

final class Probe: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let window: NSWindow
    init(width: Double, height: Double) {
        let cfg = WKWebViewConfiguration()
        if let f = ProcessInfo.processInfo.environment["INJECT_JS"], let src = try? String(contentsOfFile: f, encoding: .utf8) {
            cfg.userContentController.addUserScript(WKUserScript(source: src, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        view = WKWebView(frame: NSRect(x: 0, y: 0, width: width, height: height), configuration: cfg)
        window = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: width, height: height),
                          styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = view
        window.appearance = NSAppearance(named: .darkAqua)
        super.init()
        view.perform(NSSelectorFromString("_setWindowOcclusionDetectionEnabled:"), with: false)
        view.navigationDelegate = self
        window.orderFrontRegardless()
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { out("loaded") }
}

let probe = Probe(width: w, height: h)
probe.view.load(URLRequest(url: url))

func pids() -> String {
    let wc = (probe.view.value(forKey: "_webProcessIdentifier") as? NSNumber)?.intValue ?? -1
    let gpu = (probe.view.value(forKey: "_gpuProcessIdentifier") as? NSNumber)?.intValue ?? -1
    return "pids \(wc) \(gpu) scale \(probe.window.backingScaleFactor)"
}

func handle(_ line: String) {
    if line == "quit" { exit(0) }
    if line == "pid" { out(pids()); return }
    if line == "hide" { probe.window.orderOut(nil); out("hidden"); return }
    if line == "show" { probe.window.orderFrontRegardless(); out("shown"); return }
    if line.hasPrefix("layers") {
        var lines: [String] = []
        var total = 0
        func walk(_ l: CALayer, _ d: Int) {
            let f = l.convert(l.bounds, to: probe.view.layer!)
            var info = ""
            if let c = l.contents {
                let cf = c as CFTypeRef
                if CFGetTypeID(cf) == IOSurfaceGetTypeID() {
                    let s = unsafeBitCast(cf, to: IOSurfaceRef.self)
                    let bytes = IOSurfaceGetAllocSize(s)
                    total += bytes
                    info = "IOSurface \(IOSurfaceGetWidth(s))x\(IOSurfaceGetHeight(s)) \(String(format: "%.1f", Double(bytes)/1048576))MB id=\(IOSurfaceGetID(s)) fmt=\(IOSurfaceGetPixelFormat(s))"
                } else {
                    info = "contents \(type(of: c)) \(String(describing: c).prefix(400))"
                }
            }
            let name = l.name ?? ""
            lines.append(String(repeating: " ", count: d) + "\(type(of: l)) \(name) [\(Int(f.minX)),\(Int(f.minY)) \(Int(f.width))x\(Int(f.height))] op=\(l.opacity) hidden=\(l.isHidden) \(info)")
            for s in l.sublayers ?? [] { walk(s, d + 1) }
        }
        walk(probe.view.layer!, 0)
        let f = String(line.dropFirst(7))
        try? lines.joined(separator: "\n").write(toFile: f, atomically: true, encoding: .utf8)
        out("layers written \(lines.count)")
        return
    }
    if line.hasPrefix("tree ") {
        let f = String(line.dropFirst(5))
        let t = (probe.view.perform(NSSelectorFromString("_caLayerTreeAsText"))?.takeUnretainedValue() as? String) ?? "?"
        try? t.write(toFile: f, atomically: true, encoding: .utf8)
        out("tree written \(t.count)")
        return
    }
    if line.hasPrefix("js ") {
        let code = String(line.dropFirst(3))
        probe.view.callAsyncJavaScript(code, arguments: [:], in: nil, in: .page) { r in
            switch r {
            case .success(let v): out("js> \(String(describing: v))")
            case .failure(let e): out("js! \(e)")
            }
        }
        return
    }
    out("? \(line)")
}

Thread.detachNewThread {
    while true {
        guard let fh = FileHandle(forReadingAtPath: fifo) else { sleep(1); continue }
        let data = fh.readDataToEndOfFile()
        let text = String(data: data, encoding: .utf8) ?? ""
        for l in text.split(separator: "\n") {
            let s = String(l)
            DispatchQueue.main.async { handle(s) }
        }
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 2) { out(pids()) }
app.run()
