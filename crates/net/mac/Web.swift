import AppKit
import WebKit

/// The two web views the core drives: one runs its requests and shows Instagram's login page, the
/// other keeps Instagram's chat socket open and is never on screen.
@MainActor
final class Web: NSObject {
    static let shared = Web()
    private static let main: UInt8 = 0

    private var views: [UInt8: WKWebView] = [:]
    private var window: NSWindow?
    /// Each account keeps its own cookies.
    private var store = WKWebsiteDataStore.nonPersistent()

    /// Use the cookie store `id`, and erase every store that isn't in `keep`: accounts that were removed.
    func use(store id: UUID, keep: Set<UUID>) {
        store = WKWebsiteDataStore(forIdentifier: id)
        Task {
            for old in await WKWebsiteDataStore.allDataStoreIdentifiers where old != id && !keep.contains(old) {
                try? await WKWebsiteDataStore.remove(forIdentifier: old)
            }
        }
    }

    func run(_ js: String, in view: UInt8) {
        views[view]?.evaluateJavaScript(js + ";0", completionHandler: nil)
    }

    func open(_ url: String, in view: UInt8) {
        guard let url = URL(string: url) else { return }
        if let web = views[view] {
            web.load(URLRequest(url: url))
            return
        }
        Task {
            // Nobody sees the realtime page: pictures, video, fonts and styles never download.
            let rules = view == Self.main ? nil : try? await WKContentRuleListStore.default().compileContentRuleList(
                forIdentifier: "realtime",
                encodedContentRuleList: #"[{"trigger":{"url-filter":".*","resource-type":["image","media","font","style-sheet"]},"action":{"type":"block"}}]"#
            )
            let web = views[view] ?? make(view, rules: rules)
            views[view] = web
            web.load(URLRequest(url: url))
        }
    }

    private func make(_ view: UInt8, rules: WKContentRuleList?) -> WKWebView {
        let config = WKWebViewConfiguration()
        // Hidden pages keep running: timers, the socket and our requests.
        config.websiteDataStore = store
        config.preferences.inactiveSchedulingPolicy = .none
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        config.mediaTypesRequiringUserActionForPlayback = .all
        config.applicationNameForUserAgent = "Version/26.0 Safari/605.1.15"
        if let rules { config.userContentController.add(rules) }
        // The scripts talk to `chrome.webview`, as on Windows: strings go as they are, objects as JSON.
        let raw = taqr_script(view)!
        defer { taqr_free(raw) }
        let script = String(cString: raw)
        let shim = """
        (() => {
          const h = window.webkit.messageHandlers.taqueria;
          const c = (window.chrome = window.chrome || {});
          c.webview = { postMessage: (m) => h.postMessage(typeof m === "string" ? ["s", m] : ["j", JSON.stringify(m)]) };
        })();
        """
        for source in [shim, script] {
            config.userContentController.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        config.userContentController.add(Handler(view: view), name: "taqueria")
        let web = WKWebView(frame: NSRect(x: 0, y: 0, width: 460, height: 720), configuration: config)
        web.navigationDelegate = self
        web.uiDelegate = self
        return web
    }

    func showLogin(_ show: Bool) {
        guard show else {
            window?.orderOut(nil)
            window?.contentView = nil
            fresh()
            return
        }
        guard let web = views[Self.main] else { return }
        let window = window ?? NSWindow(contentRect: web.frame, styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = "Sign in to Instagram"
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.contentView = web
        if self.window == nil { window.center() }
        self.window = window
        window.makeKeyAndOrderFront(nil)
    }

    /// Processes behind the pages (pages, network, graphics), for the memory count. WebKit has no
    /// public way to ask.
    var processes: [pid_t] {
        func pid(_ o: NSObject, _ key: String) -> pid_t? {
            o.responds(to: NSSelectorFromString(key)) ? (o.value(forKey: key) as? NSNumber)?.int32Value : nil
        }
        var all = Set(views.values.flatMap { [pid($0, "_webProcessIdentifier"), pid($0, "_gpuProcessIdentifier")] }.compactMap { $0 })
        if !views.isEmpty, let network = pid(store, "_networkProcessIdentifier") { all.insert(network) }
        return all.filter { $0 > 0 }
    }

    /// Signing in opens Instagram's heavy pages, and WebKit keeps their processes around for going
    /// back. Nobody goes back: the next page gets a new view and the old one's processes are let go.
    private func fresh() {
        guard let old = views.removeValue(forKey: Self.main) else { return }
        old.stopLoading()
        old.navigationDelegate = nil
        old.uiDelegate = nil
        old.configuration.userContentController.removeAllScriptMessageHandlers()
        let end = NSSelectorFromString("_killWebContentProcessAndResetState")
        if old.responds(to: end) { old.perform(end) }
    }

    private func id(of web: WKWebView) -> UInt8? {
        views.first { $0.value === web }?.key
    }

    /// Only Instagram's own pages may talk to the core.
    private final class Handler: NSObject, WKScriptMessageHandler {
        let view: UInt8
        init(view: UInt8) { self.view = view }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            let origin = message.frameInfo.securityOrigin
            guard message.frameInfo.isMainFrame, origin.protocol == "https", origin.host == "www.instagram.com",
                  let parts = message.body as? [String], parts.count == 2 else { return }
            taqr_message(view, parts[0] == "j", parts[1])
        }
    }
}

extension Web: WKNavigationDelegate, WKUIDelegate, NSWindowDelegate {
    func webView(_ web: WKWebView, didFinish navigation: WKNavigation!) {
        if let id = id(of: web) { taqr_navigated(id, true) }
    }

    func webView(_ web: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        failed(web, error)
    }

    func webView(_ web: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        failed(web, error)
    }

    private func failed(_ web: WKWebView, _ error: Error) {
        // Replaced by a newer navigation: that one reports for itself.
        if (error as NSError).code == NSURLErrorCancelled { return }
        if let id = id(of: web) { taqr_navigated(id, false) }
    }

    func webViewWebContentProcessDidTerminate(_ web: WKWebView) {
        if let id = id(of: web) { taqr_crashed(id) }
    }

    func webView(_ web: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = action.request.url else { return .cancel }
        if url.scheme == "about" { return .allow }
        guard url.scheme == "https" else { return .cancel }
        // The hidden page stays on Instagram. Signing in may go through Facebook, so that one is free.
        if action.targetFrame?.isMainFrame != false, id(of: web) != Self.main, url.host() != "www.instagram.com" { return .cancel }
        return .allow
    }

    func webView(_ web: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if id(of: web) == Self.main { web.load(action.request) }
        return nil
    }

    func webView(_ web: WKWebView, decideMediaCapturePermissionsFor origin: WKSecurityOrigin, initiatedBy frame: WKFrameInfo, type: WKMediaCaptureType) async -> WKPermissionDecision {
        .deny
    }

    func windowWillClose(_ notification: Notification) {
        window?.contentView = nil
        fresh()
        taqr_login_closed()
    }
}
