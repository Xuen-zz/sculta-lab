import Cocoa
import Foundation
import WebKit

final class DropWebView: WKWebView {
    var onDragActive: ((Bool) -> Void)?
    var onDropURLs: (([URL]) -> Void)?

    override init(frame: CGRect, configuration: WKWebViewConfiguration) {
        super.init(frame: frame, configuration: configuration)
        registerForDraggedTypes([.fileURL])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    private func droppedFileURLs(from sender: NSDraggingInfo) -> [URL] {
        let options: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]
        return (sender.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: options) as? [URL]) ?? []
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        let urls = droppedFileURLs(from: sender)
        if !urls.isEmpty {
            onDragActive?(true)
            return .copy
        }
        return super.draggingEntered(sender)
    }

    override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        let urls = droppedFileURLs(from: sender)
        if !urls.isEmpty {
            return .copy
        }
        return super.draggingUpdated(sender)
    }

    override func draggingExited(_ sender: NSDraggingInfo?) {
        onDragActive?(false)
        super.draggingExited(sender)
    }

    override func draggingEnded(_ sender: NSDraggingInfo) {
        onDragActive?(false)
        super.draggingEnded(sender)
    }

    override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool {
        if !droppedFileURLs(from: sender).isEmpty {
            return true
        }
        return super.prepareForDragOperation(sender)
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let urls = droppedFileURLs(from: sender)
        onDragActive?(false)
        if !urls.isEmpty {
            onDropURLs?(urls)
            return true
        }
        return super.performDragOperation(sender)
    }
}

final class LabApp: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
    private var window: NSWindow?
    private var webView: DropWebView?
    private var viewer: Process?
    private var startedViewer = false
    private var pageURL = URL(string: "http://127.0.0.1:8765/")!
    private var pageLoaded = false
    private var pendingDropURLs: [URL] = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        do {
            try bootstrapAndShow()
        } catch {
            presentFatal(error.localizedDescription)
        }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        if urls.isEmpty { return }
        if pageLoaded {
            handleDroppedURLs(urls)
        } else {
            pendingDropURLs.append(contentsOf: urls)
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

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        pageLoaded = true
        if !pendingDropURLs.isEmpty {
            let queued = pendingDropURLs
            pendingDropURLs.removeAll()
            handleDroppedURLs(queued)
        }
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
        env["SCULTA_APP_VERSION"] = "0.4.1"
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
        let view = DropWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = self
        view.uiDelegate = self
        view.allowsBackForwardNavigationGestures = false
        view.onDragActive = { [weak self] active in
            self?.evalJS("window.__scultaSetDragging && window.__scultaSetDragging(\(active ? "true" : "false"));")
        }
        view.onDropURLs = { [weak self] urls in
            self?.handleDroppedURLs(urls)
        }

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1400, height: 900),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Sculta Lab 0.4.1"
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
        panel.allowsOtherFileTypes = true
        if parameters.allowsDirectories {
            panel.canChooseFiles = false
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
        return version == "0.4.1" && remoteCommit == commit && root == work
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

    private func evalJS(_ script: String) {
        DispatchQueue.main.async { [weak self] in
            self?.webView?.evaluateJavaScript(script, completionHandler: nil)
        }
    }

    private func jsString(_ value: String) -> String {
        if let data = try? JSONSerialization.data(withJSONObject: [value]),
           let arr = String(data: data, encoding: .utf8),
           arr.count >= 2 {
            return String(arr.dropFirst().dropLast())
        }
        return "\"\""
    }

    private func reportDropError(_ message: String) {
        evalJS("window.__scultaDropError && window.__scultaDropError(\(jsString(message)));")
    }

    private func handleDroppedURLs(_ urls: [URL]) {
        let baseURL = self.pageURL
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self else { return }
            do {
                try self.processDroppedURLs(urls, baseURL: baseURL)
            } catch {
                self.reportDropError("拖入加载失败：\(error.localizedDescription)")
            }
        }
    }

    private func collectFiles(in directory: URL) -> [(String, URL)] {
        let fm = FileManager.default
        let stdBase = directory.standardizedFileURL.path
        guard let enumerator = fm.enumerator(
            at: directory,
            includingPropertiesForKeys: [.isRegularFileKey, .isDirectoryKey],
            options: [.skipsHiddenFiles]
        ) else {
            return []
        }
        var items: [(String, URL)] = []
        for case let fileURL as URL in enumerator {
            let name = fileURL.lastPathComponent
            if name == "__MACOSX" || name == ".git" || name == "node_modules" || name == "target" {
                enumerator.skipDescendants()
                continue
            }
            let values = try? fileURL.resourceValues(forKeys: [.isRegularFileKey])
            if values?.isRegularFile == true {
                let fullPath = fileURL.standardizedFileURL.path
                var rel = fullPath.hasPrefix(stdBase + "/") ? String(fullPath.dropFirst(stdBase.count + 1)) : name
                if rel.isEmpty { rel = name }
                items.append((rel, fileURL))
            }
        }
        return items
    }

    private func pickEntry(from files: [(String, URL)]) -> (String, String, URL)? {
        let sorted = files.sorted { $0.0 < $1.0 }
        let baseName: ((String, URL)) -> String = { URL(fileURLWithPath: $0.0).lastPathComponent.lowercased() }
        if let m = sorted.first(where: { baseName($0) == "model.glb" }) { return ("glb", m.0, m.1) }
        if let m = sorted.first(where: { baseName($0).hasSuffix(".glb") }) { return ("glb", m.0, m.1) }
        if let m = sorted.first(where: { baseName($0).hasSuffix(".gltf") }) { return ("gltf", m.0, m.1) }
        if let m = sorted.first(where: { baseName($0) == "model.sculta" }) { return ("sculta", m.0, m.1) }
        if let m = sorted.first(where: { baseName($0).hasSuffix(".sculta") }) { return ("sculta", m.0, m.1) }
        if let m = sorted.first(where: { baseName($0).hasSuffix(".zip") }) { return ("zip", m.0, m.1) }
        return nil
    }

    private func postBytes(to url: URL, data: Data) throws -> Data {
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.httpBody = data
        req.timeoutInterval = 120
        let sem = DispatchSemaphore(value: 0)
        var outData: Data?
        var outResp: HTTPURLResponse?
        var outErr: Error?
        URLSession.shared.dataTask(with: req) { data, resp, err in
            outData = data
            outResp = resp as? HTTPURLResponse
            outErr = err
            sem.signal()
        }.resume()
        sem.wait()
        if let outErr { throw outErr }
        let code = outResp?.statusCode ?? 0
        guard (200..<300).contains(code) else {
            let msg = outData.flatMap { String(data: $0, encoding: .utf8) } ?? "HTTP \(code)"
            throw LabError.message(msg)
        }
        return outData ?? Data()
    }

    private func uploadBundle(_ files: [(String, URL)], baseURL: URL) throws {
        guard let resetURL = URL(string: "/dropped-reset", relativeTo: baseURL) else {
            throw LabError.message("无效的本地服务地址")
        }
        _ = try postBytes(to: resetURL, data: Data())
        for (rel, fileURL) in files {
            guard var comp = URLComponents(url: baseURL, resolvingAgainstBaseURL: false) else { continue }
            comp.path = "/dropped-upload"
            comp.queryItems = [URLQueryItem(name: "path", value: rel)]
            guard let uploadURL = comp.url else { continue }
            let data = try Data(contentsOf: fileURL)
            _ = try postBytes(to: uploadURL, data: data)
        }
    }

    private func processDroppedURLs(_ urls: [URL], baseURL: URL) throws {
        let fm = FileManager.default
        if urls.count == 1 {
            let url = urls[0]
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: url.path, isDirectory: &isDir) else {
                throw LabError.message("找不到文件：\(url.lastPathComponent)")
            }
            if isDir.boolValue {
                let files = collectFiles(in: url)
                try openFileSet(files, label: url.lastPathComponent, baseURL: baseURL)
                return
            }
            let ext = url.pathExtension.lowercased()
            if ext == "zip" {
                try openZipFile(url, baseURL: baseURL)
                return
            }
            if ext == "sculta" {
                let text = try String(contentsOf: url, encoding: .utf8)
                evalJS("window.__scultaOpenDroppedScript && window.__scultaOpenDroppedScript(\(jsString(url.lastPathComponent)), \(jsString(text)));")
                return
            }
            if ext == "glb" {
                try uploadBundle([(url.lastPathComponent, url)], baseURL: baseURL)
                evalJS("window.__scultaOpenDropped && window.__scultaOpenDropped(\"glb\", \(jsString(url.lastPathComponent)), \(jsString(url.lastPathComponent)));")
                return
            }
            if ext == "gltf" {
                let parent = url.deletingLastPathComponent()
                let files = collectFiles(in: parent)
                let entryRel = url.lastPathComponent
                let bundle = files.isEmpty ? [(entryRel, url)] : files
                try uploadBundle(bundle, baseURL: baseURL)
                evalJS("window.__scultaOpenDropped && window.__scultaOpenDropped(\"gltf\", \(jsString(entryRel)), \(jsString(url.lastPathComponent)));")
                return
            }
            throw LabError.message("不支持的文件类型：\(url.lastPathComponent)（支持 .glb、.gltf、.sculta、.zip 或文件夹）")
        }

        var collected: [(String, URL)] = []
        for url in urls {
            var isDir: ObjCBool = false
            if fm.fileExists(atPath: url.path, isDirectory: &isDir) {
                if isDir.boolValue {
                    let prefix = url.lastPathComponent
                    for (rel, subURL) in collectFiles(in: url) {
                        collected.append(("\(prefix)/\(rel)", subURL))
                    }
                } else {
                    collected.append((url.lastPathComponent, url))
                }
            }
        }
        try openFileSet(collected, label: "拖入文件", baseURL: baseURL)
    }

    private func openFileSet(_ files: [(String, URL)], label: String, baseURL: URL) throws {
        guard let (kind, entryRel, entryURL) = pickEntry(from: files) else {
            throw LabError.message("\(label) 里没有找到 .glb、.gltf、.sculta 或 .zip 文件")
        }
        let displayName = entryURL.lastPathComponent
        if kind == "zip" {
            try openZipFile(entryURL, baseURL: baseURL)
            return
        }
        if kind == "sculta" {
            let text = try String(contentsOf: entryURL, encoding: .utf8)
            evalJS("window.__scultaOpenDroppedScript && window.__scultaOpenDroppedScript(\(jsString(displayName)), \(jsString(text)));")
            return
        }
        if kind == "glb" {
            try uploadBundle([(displayName, entryURL)], baseURL: baseURL)
            evalJS("window.__scultaOpenDropped && window.__scultaOpenDropped(\"glb\", \(jsString(displayName)), \(jsString(displayName)));")
            return
        }
        try uploadBundle(files, baseURL: baseURL)
        evalJS("window.__scultaOpenDropped && window.__scultaOpenDropped(\"gltf\", \(jsString(entryRel)), \(jsString(displayName)));")
    }

    private func openZipFile(_ url: URL, baseURL: URL) throws {
        guard var comp = URLComponents(url: baseURL, resolvingAgainstBaseURL: false) else {
            throw LabError.message("无效的本地服务地址")
        }
        comp.path = "/dropped-zip"
        comp.queryItems = [URLQueryItem(name: "name", value: url.lastPathComponent)]
        guard let zipURL = comp.url else { throw LabError.message("无法构造解压请求") }
        let data = try Data(contentsOf: url)
        let respData = try postBytes(to: zipURL, data: data)
        guard let json = try? JSONSerialization.jsonObject(with: respData) as? [String: Any],
              json["ok"] as? Bool == true,
              let kind = json["kind"] as? String else {
            let errText = (try? JSONSerialization.jsonObject(with: respData) as? [String: Any])?["error"] as? String
            throw LabError.message(errText ?? "无法解析 \(url.lastPathComponent)")
        }
        let name = json["name"] as? String ?? url.lastPathComponent
        if kind == "sculta" {
            let script = json["script"] as? String ?? ""
            evalJS("window.__scultaOpenDroppedScript && window.__scultaOpenDroppedScript(\(jsString(name)), \(jsString(script)));")
        } else {
            let entry = json["entry"] as? String ?? name
            evalJS("window.__scultaOpenDropped && window.__scultaOpenDropped(\(jsString(kind)), \(jsString(entry)), \(jsString(name)));")
        }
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
