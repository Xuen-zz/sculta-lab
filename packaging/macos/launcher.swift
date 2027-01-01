import Cocoa
import Foundation
import UniformTypeIdentifiers
import WebKit

final class LabApp: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
    private var window: NSWindow?
    private var webView: WKWebView?
    private var viewer: Process?
    private var startedViewer = false
    private var pageURL = URL(string: "http://127.0.0.1:8765/")!

    func applicationDidFinishLaunching(_ notification: Notification) {
        do {
            try bootstrapAndShow()
        } catch {
            presentFatal(error.localizedDescription)
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    func applicationWillTerminate(_ notification: Notification) {
        stopViewerIfOwned()
    }

    func windowWillClose(_ notification: Notification) {
        NSApp.terminate(nil)
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        guard let url = navigationAction.request.url else {
            decisionHandler(.cancel)
            return
        }
        if url.scheme == "about" || isLocalViewerURL(url) {
            decisionHandler(.allow)
            return
        }
        decisionHandler(.cancel)
    }

    private func bootstrapAndShow() throws {
        let bundleLab = try bundleLabRoot()
        let work = try prepareWorkingCopy(from: bundleLab)
        let preferred = ProcessInfo.processInfo.environment["SCULTA_VIEWER_ADDR"] ?? "127.0.0.1:8765"
        let (host, preferredPort) = parseAddr(preferred)
        let expectedCommit = packageCommit(work: work)
        var port = preferredPort
        if portOpen(host: host, port: port) && !viewerMatches(host: host, port: port, work: work, commit: expectedCommit) {
            port = freePort(host: host, startingAt: preferredPort + 1)
        }
        let addr = "\(host):\(port)"
        pageURL = URL(string: "http://\(addr)/") ?? pageURL

        var env = ProcessInfo.processInfo.environment
        env["SCULTA_LAB_ROOT"] = work
        env["SCULTA"] = work + "/vendor/sculta/target/release/sculta"
        env["SCULTA_BIN"] = work + "/vendor/sculta/target/release/sculta"
        env["SCULTA_WASM"] = work + "/vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm"
        env["SCULTA_VIEWER_WEB"] = work + "/viewer/web"
        env["SCULTA_VIEWER_ADDR"] = addr
        env["SCULTA_APP_VERSION"] = "0.3.0"
        env["SCULTA_BUILD_COMMIT"] = expectedCommit
        env["PATH"] = work + "/bin:" + (env["PATH"] ?? "/usr/bin:/bin")
        FileManager.default.changeCurrentDirectoryPath(work)

        if !portOpen(host: host, port: port) {
            try startViewer(work: work, environment: env)
            startedViewer = true
            try waitForPort(host: host, port: port)
        }

        showWindow()
        webView?.load(URLRequest(url: pageURL))
    }

    private func bundleLabRoot() throws -> String {
        let exe = Bundle.main.executableURL?.resolvingSymlinksInPath()
        guard let macosDir = exe?.deletingLastPathComponent() else {
            throw LabError.message("cannot resolve the app executable path")
        }
        let lab = macosDir.appendingPathComponent("../Resources/lab").standardizedFileURL
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: lab.path, isDirectory: &isDir), isDir.boolValue else {
            throw LabError.message("the app is missing Contents/Resources/lab")
        }
        return lab.path
    }

    private func prepareWorkingCopy(from bundleLab: String) throws -> String {
        let home = NSHomeDirectory()
        let support = home + "/Library/Application Support/Sculta Lab"
        let work = support + "/lab"
        try FileManager.default.createDirectory(atPath: support, withIntermediateDirectories: true)

        let stampSrc = bundleLab + "/PACKAGE_ID"
        let stampDst = work + "/PACKAGE_ID"
        let srcStamp = try? String(contentsOfFile: stampSrc, encoding: .utf8)
        let dstStamp = try? String(contentsOfFile: stampDst, encoding: .utf8)
        if srcStamp == nil || srcStamp != dstStamp {
            let preserved = support + "/preserved-models"
            try? FileManager.default.removeItem(atPath: preserved)
            let existingModels = work + "/models"
            if FileManager.default.fileExists(atPath: existingModels) {
                try? FileManager.default.copyItem(atPath: existingModels, toPath: preserved)
            }
            try? FileManager.default.removeItem(atPath: work)
            try FileManager.default.copyItem(atPath: bundleLab, toPath: work)
            try restoreUserModels(from: preserved, into: work + "/models", packaged: bundleLab + "/models")
            try? FileManager.default.removeItem(atPath: preserved)
        }
        return work
    }

    private func restoreUserModels(from preserved: String, into models: String, packaged: String) throws {
        let fm = FileManager.default
        guard fm.fileExists(atPath: preserved) else { return }
        try fm.createDirectory(atPath: models, withIntermediateDirectories: true)
        let names = (try? fm.contentsOfDirectory(atPath: preserved)) ?? []
        for name in names {
            let source = preserved + "/" + name
            let destination = models + "/" + name
            let packagedPath = packaged + "/" + name
            if !fm.fileExists(atPath: packagedPath) {
                if fm.fileExists(atPath: destination) {
                    try? fm.removeItem(atPath: destination)
                }
                try fm.copyItem(atPath: source, toPath: destination)
            }
        }
    }

    private func startViewer(work: String, environment: [String: String]) throws {
        let logPath = NSHomeDirectory() + "/Library/Application Support/Sculta Lab/viewer.log"
        FileManager.default.createFile(atPath: logPath, contents: nil)
        let log = try FileHandle(forWritingTo: URL(fileURLWithPath: logPath))
        log.seekToEndOfFile()

        let process = Process()
        process.executableURL = URL(fileURLWithPath: work + "/bin/sculta-viewer")
        process.currentDirectoryURL = URL(fileURLWithPath: work)
        process.standardOutput = log
        process.standardError = log
        process.environment = environment
        try process.run()
        viewer = process
    }

    private func waitForPort(host: String, port: Int) throws {
        for _ in 0..<80 {
            if portOpen(host: host, port: port) {
                return
            }
            if let viewer, !viewer.isRunning {
                throw LabError.message("the viewer exited before it started listening; see viewer.log")
            }
            Thread.sleep(forTimeInterval: 0.15)
        }
        stopViewerIfOwned()
        throw LabError.message("the viewer did not start on localhost")
    }

    private func showWindow() {
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.add(self, name: "exportGlb")
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = self
        view.uiDelegate = self
        view.allowsBackForwardNavigationGestures = false

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1400, height: 900),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Sculta Lab 0.3.0"
        window.minSize = NSSize(width: 960, height: 640)
        window.center()
        window.contentView = view
        window.delegate = self
        window.makeKeyAndOrderFront(nil)
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)

        self.window = window
        self.webView = view
        installMenu()
    }

    private func installMenu() {
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        mainMenu.addItem(appItem)
        let appMenu = NSMenu()
        appMenu.addItem(
            withTitle: "Quit Sculta Lab",
            action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q"
        )
        appItem.submenu = appMenu
        NSApp.mainMenu = mainMenu
    }

    func webView(
        _ webView: WKWebView,
        runOpenPanelWith parameters: WKOpenPanelParameters,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping ([URL]?) -> Void
    ) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.allowsOtherFileTypes = false
        if parameters.allowsDirectories {
            panel.canChooseFiles = false
        } else {
            var types: [UTType] = [.plainText]
            for ext in ["sculta", "glb", "gltf"] {
                if let type = UTType(filenameExtension: ext) {
                    types.append(type)
                }
            }
            panel.allowedContentTypes = types
        }
        panel.begin { response in
            completionHandler(response == .OK ? panel.urls : nil)
        }
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.name == "exportGlb", let encoded = message.body as? String, let data = Data(base64Encoded: encoded) else {
            return
        }
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.nameFieldStringValue = "model.glb"
        panel.begin { response in
            guard response == .OK, let url = panel.url else { return }
            try? data.write(to: url)
        }
    }

    private func stopViewerIfOwned() {
        guard startedViewer, let viewer, viewer.isRunning else { return }
        viewer.terminate()
        viewer.waitUntilExit()
        startedViewer = false
    }

    private func presentFatal(_ message: String) {
        let alert = NSAlert()
        alert.messageText = "Sculta Lab"
        alert.informativeText = message
        alert.alertStyle = .critical
        alert.runModal()
        NSApp.terminate(nil)
    }

    private func parseAddr(_ addr: String) -> (String, Int) {
        if let colon = addr.lastIndex(of: ":") {
            let host = String(addr[..<colon])
            let port = Int(addr[addr.index(after: colon)...]) ?? 8765
            return (host.isEmpty ? "127.0.0.1" : host, port)
        }
        return ("127.0.0.1", 8765)
    }

    private func packageCommit(work: String) -> String {
        guard let text = try? String(contentsOfFile: work + "/PACKAGE_ID", encoding: .utf8) else {
            return "unknown"
        }
        for line in text.split(separator: "\n") {
            if line.hasPrefix("viewer=") {
                return String(line.dropFirst("viewer=".count))
            }
        }
        return "unknown"
    }

    private func viewerMatches(host: String, port: Int, work: String, commit: String) -> Bool {
        guard let url = URL(string: "http://\(host):\(port)/version.json"),
              let data = try? Data(contentsOf: url),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return false
        }
        let version = json["version"] as? String ?? ""
        let remoteCommit = json["commit"] as? String ?? ""
        let root = json["root"] as? String ?? json["cwd"] as? String ?? ""
        return version == "0.3.0" && remoteCommit == commit && root == work
    }

    private func freePort(host: String, startingAt: Int) -> Int {
        for port in startingAt..<(startingAt + 40) {
            if !portOpen(host: host, port: port) {
                return port
            }
        }
        return startingAt
    }

    private func portOpen(host: String, port: Int) -> Bool {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        if fd < 0 { return false }
        defer { close(fd) }
        var addr = sockaddr_in()
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = in_port_t(UInt16(port).bigEndian)
        guard inet_pton(AF_INET, host, &addr.sin_addr) == 1 else { return false }
        let result = withUnsafePointer(to: &addr) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                connect(fd, sockPtr, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        return result == 0
    }

    private func isLocalViewerURL(_ url: URL) -> Bool {
        guard let host = url.host else { return false }
        return host == "127.0.0.1" || host == "localhost"
    }
}

enum LabError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self {
        case .message(let text):
            return text
        }
    }
}

let app = NSApplication.shared
let delegate = LabApp()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
