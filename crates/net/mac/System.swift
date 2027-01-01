import AppKit
import Darwin
import ServiceManagement
import UserNotifications

@_cdecl("taq_accent") func taq_accent() -> UInt32 {
    guard let c = NSColor.controlAccentColor.usingColorSpace(.sRGB) else { return 0x0095F6 }
    func part(_ v: CGFloat) -> UInt32 { UInt32((min(max(v, 0), 1) * 255).rounded()) }
    return part(c.redComponent) << 16 | part(c.greenComponent) << 8 | part(c.blueComponent)
}

@_cdecl("taq_dark") func taq_dark() -> Bool {
    UserDefaults.standard.string(forKey: "AppleInterfaceStyle") == "Dark"
}

@_cdecl("taq_watch_theme") func taq_watch_theme() {
    for name in ["AppleInterfaceThemeChangedNotification", "AppleColorPreferencesChangedNotification"] {
        DistributedNotificationCenter.default().addObserver(forName: .init(name), object: nil, queue: .main) { _ in
            // The new colors are readable a beat after the news.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { taqr_theme_changed() }
        }
    }
}

// MARK: the window

/// The app's own window, not the sign-in one or a panel.
@MainActor func mainWindow() -> NSWindow? {
    NSApp?.windows.first { $0.title == "taqueria" && !($0 is NSPanel) }
}

private nonisolated(unsafe) var onScreen = true

@_cdecl("taq_window_show") func taq_window_show() {
    onMain {
        onScreen = true
        guard let w = mainWindow() else { return }
        if w.isMiniaturized { w.deminiaturize(nil) }
        w.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }
}

@_cdecl("taq_window_hide") func taq_window_hide() {
    onScreen = false
    onMain { mainWindow()?.orderOut(nil) }
}

/// Visible and not minimized; readable from any thread.
@_cdecl("taq_window_on_screen") func taq_window_on_screen() -> Bool {
    if Thread.isMainThread { return MainActor.assumeIsolated { mainWindow().map { $0.isVisible && !$0.isMiniaturized } ?? onScreen } }
    return onScreen
}

@_cdecl("taq_window_dark") func taq_window_dark(_ dark: Bool) {
    onMain { mainWindow()?.appearance = NSAppearance(named: dark ? .darkAqua : .aqua) }
}

// MARK: Dock and menu bar

@_cdecl("taq_badge") func taq_badge(_ n: UInt32) {
    onMain { NSApp.dockTile.badgeLabel = n == 0 ? nil : String(n) }
}

@_cdecl("taq_bounce") func taq_bounce() {
    onMain { NSApp.requestUserAttention(.informationalRequest) }
}

@MainActor private final class Tray: NSObject {
    static let shared = Tray()
    private var item: NSStatusItem?

    func start() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = Self.mark
        item.button?.setAccessibilityLabel("taqueria")
        let menu = NSMenu()
        for (title, event) in [("Open taqueria", 0), ("", 0), ("Home", 2), ("Messages", 3), ("Notifications", 4), ("New Message", 5), ("", 0), ("Quit taqueria", 1)] {
            if title.isEmpty {
                menu.addItem(.separator())
                continue
            }
            let row = menu.addItem(withTitle: title, action: #selector(pick), keyEquivalent: "")
            row.tag = event
            row.target = self
        }
        item.menu = menu
        self.item = item
        // Clicking the Dock icon brings a hidden window back.
        NSAppleEventManager.shared().setEventHandler(self, andSelector: #selector(reopen), forEventClass: AEEventClass(kCoreEventClass), andEventID: AEEventID(kAEReopenApplication))
    }

    @objc private func pick(_ row: NSMenuItem) { taqr_tray(Int32(row.tag)) }
    @objc private func reopen(_ event: NSAppleEventDescriptor, _ reply: NSAppleEventDescriptor) { taqr_tray(0) }

    /// The "t." from the logo, as a template so the menu bar colors it.
    private static var mark: NSImage {
        let image = NSImage(size: NSSize(width: 18, height: 18), flipped: true) { _ in
            let k = 18.0 / 760
            func p(_ x: Double, _ y: Double) -> NSPoint { NSPoint(x: (x - 157) * k, y: (y - 110) * k) }
            let t = NSBezierPath()
            t.move(to: p(405, 225))
            t.line(to: p(405, 590))
            t.curve(to: p(570, 755), controlPoint1: p(405, 681), controlPoint2: p(479, 755))
            t.move(to: p(300, 395))
            t.line(to: p(585, 395))
            t.lineWidth = 136 * k
            t.lineCapStyle = .round
            NSColor.black.setStroke()
            t.stroke()
            NSColor.black.setFill()
            let c = p(778, 753), r = 72 * k
            NSBezierPath(ovalIn: NSRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2)).fill()
            return true
        }
        image.isTemplate = true
        return image
    }
}

@_cdecl("taq_tray_start") func taq_tray_start() {
    onMain { Tray.shared.start() }
}

/// Start at login. False if macOS said no.
@_cdecl("taq_login_item") func taq_login_item(_ on: Bool) -> Bool {
    do {
        if on { try SMAppService.mainApp.register() } else if SMAppService.mainApp.status == .enabled { try SMAppService.mainApp.unregister() }
        return true
    } catch {
        return false
    }
}

// MARK: notifications

private final class Notifier: NSObject, UNUserNotificationCenterDelegate, @unchecked Sendable {
    static let shared = Notifier()
    /// Notifications need an app bundle; a bare binary has none.
    let center = Bundle.main.bundleIdentifier == nil ? nil : UNUserNotificationCenter.current()

    func start() {
        guard let center else { return }
        center.delegate = self
        let reply = UNTextInputNotificationAction(identifier: "reply", title: "Reply", options: [], textInputButtonTitle: "Send", textInputPlaceholder: "Message")
        center.setNotificationCategories([UNNotificationCategory(identifier: "message", actions: [reply], intentIdentifiers: [])])
        center.requestAuthorization(options: [.alert, .badge, .sound]) { _, _ in }
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification, withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        // The app only sends one when it should show.
        done([.banner, .list])
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        let tag = response.notification.request.identifier
        if let typed = response as? UNTextInputNotificationResponse {
            taqr_toast(tag, typed.userText)
        } else if response.actionIdentifier == UNNotificationDefaultActionIdentifier {
            taqr_toast(tag, nil)
        }
        done()
    }
}

@_cdecl("taq_toast_start") func taq_toast_start() { Notifier.shared.start() }

@_cdecl("taq_toast") func taq_toast(_ tag: UnsafePointer<CChar>, _ title: UnsafePointer<CChar>, _ body: UnsafePointer<CChar>, _ reply: Bool, _ icon: UnsafePointer<CChar>?) {
    guard let center = Notifier.shared.center else { return }
    let content = UNMutableNotificationContent()
    content.title = String(cString: title)
    content.body = String(cString: body)
    content.threadIdentifier = String(cString: tag)
    if reply { content.categoryIdentifier = "message" }
    if let icon {
        // macOS moves the file it's given, so it gets a copy.
        let from = URL(fileURLWithPath: String(cString: icon))
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("taqueria-\(UUID().uuidString).\(from.pathExtension.isEmpty ? "jpg" : from.pathExtension)")
        if (try? FileManager.default.copyItem(at: from, to: copy)) != nil, let picture = try? UNNotificationAttachment(identifier: "icon", url: copy) { content.attachments = [picture] }
    }
    center.add(UNNotificationRequest(identifier: String(cString: tag), content: content, trigger: nil))
}

// MARK: memory

private func footprint(_ pid: pid_t) -> UInt64 {
    var info = rusage_info_v4()
    let ok = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) } }
    return ok == 0 ? info.ri_phys_footprint : 0
}

private nonisolated(unsafe) var pages: [pid_t] = []

/// What Activity Monitor counts for the app and the processes behind its hidden pages, in bytes.
@_cdecl("taq_memory") func taq_memory() -> UInt64 {
    onMain { pages = Web.shared.processes }
    return pages.reduce(footprint(getpid())) { $0 + footprint($1) }
}

/// The app alone.
@_cdecl("taq_footprint") func taq_footprint() -> UInt64 { footprint(getpid()) }
