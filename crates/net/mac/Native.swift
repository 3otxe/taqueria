import AppKit
import CoreSpotlight
import QuickLookUI
import UniformTypeIdentifiers

// The parts of the interface macOS draws: menus, the share menu, Quick Look, glass, Spotlight.
// Places are in the window's content, points from the top left, as GPUI counts.

@_silgen_name("taqr_menu") func taqr_menu(_ token: UInt64, _ index: Int32)
@_silgen_name("taqr_dock") func taqr_dock(_ face: Int32)
@_silgen_name("taqr_bar") func taqr_bar(_ bar: UnsafePointer<CChar>, _ item: Int32)

private func decode<T: Decodable>(_ json: UnsafePointer<CChar>) -> T? {
    try? JSONDecoder().decode(T.self, from: Data(String(cString: json).utf8))
}

@MainActor private func content() -> NSView? { mainWindow()?.contentView }

@MainActor private func place(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, in view: NSView) -> NSRect {
    NSRect(x: x, y: view.isFlipped ? y : view.bounds.height - y - h, width: w, height: h)
}

// MARK: menus

private struct MenuRow: Decodable {
    let label: String
    let header, danger, checked, line: Bool
    let symbol: String
}

@MainActor private final class Menu: NSObject {
    private var picked: Int32 = -1

    /// Blocks until the menu closes; the app keeps drawing meanwhile.
    func run(_ rows: [MenuRow], at point: NSPoint, in view: NSView) -> Int32 {
        let menu = NSMenu()
        menu.autoenablesItems = false
        for (i, row) in rows.enumerated() {
            if row.line { menu.addItem(.separator()) }
            if row.header {
                menu.addItem(.sectionHeader(title: row.label))
                continue
            }
            let item = menu.addItem(withTitle: row.label, action: #selector(pick), keyEquivalent: "")
            item.target = self
            item.tag = i
            item.state = row.checked ? .on : .off
            if !row.symbol.isEmpty { item.image = NSImage(systemSymbolName: row.symbol, accessibilityDescription: nil) }
            if row.danger {
                item.attributedTitle = NSAttributedString(string: row.label, attributes: [.foregroundColor: NSColor.systemRed, .font: NSFont.menuFont(ofSize: 0)])
                item.image = item.image?.withSymbolConfiguration(.init(paletteColors: [.systemRed]))
            }
        }
        menu.popUp(positioning: nil, at: point, in: view)
        return picked
    }

    @objc private func pick(_ item: NSMenuItem) { picked = Int32(item.tag) }
}

@_cdecl("taq_menu") func taq_menu(_ json: UnsafePointer<CChar>, _ x: Double, _ y: Double, _ token: UInt64) {
    let rows: [MenuRow] = decode(json) ?? []
    onMain {
        guard let view = content() else { return taqr_menu(token, -1) }
        taqr_menu(token, Menu().run(rows, at: place(x, y, 0, 0, in: view).origin, in: view))
    }
}

/// `items`: web links and file paths.
@_cdecl("taq_share") func taq_share(_ json: UnsafePointer<CChar>, _ x: Double, _ y: Double) {
    let items: [String] = decode(json) ?? []
    onMain {
        guard let view = content() else { return }
        let urls = items.compactMap { $0.hasPrefix("/") ? URL(fileURLWithPath: $0) : URL(string: $0) }
        guard !urls.isEmpty else { return }
        NSSharingServicePicker(items: urls).show(relativeTo: place(x, y, 1, 1, in: view), of: view, preferredEdge: .minY)
    }
}

@_cdecl("taq_haptic") func taq_haptic() {
    onMain { NSHapticFeedbackManager.defaultPerformer.perform(.generic, performanceTime: .now) }
}

// MARK: Quick Look

@MainActor private final class Preview: NSObject, @preconcurrency QLPreviewPanelDataSource {
    static let shared = Preview()
    private var file: NSURL?

    func show(_ path: String) {
        guard let panel = QLPreviewPanel.shared() else { return }
        file = NSURL(fileURLWithPath: path)
        panel.dataSource = self
        panel.reloadData()
        panel.makeKeyAndOrderFront(nil)
    }

    func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int { file == nil ? 0 : 1 }
    func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> (any QLPreviewItem)! { file }
}

@_cdecl("taq_quick_look") func taq_quick_look(_ path: UnsafePointer<CChar>) {
    let path = String(cString: path)
    onMain { Preview.shared.show(path) }
}

// MARK: glass

private struct Scene: Decodable {
    struct Pane: Decodable, Equatable { let id: String; let x, y, w, h, r: CGFloat }
    struct Face: Decodable, Equatable { let name, initials, file: String }
    struct Dock: Decodable, Equatable { let x, y, w, h, zoom: CGFloat; let unread: Int; let accent: UInt32; let faces: [Face] }
    /// A floating bar of buttons: the sidebar, back and forward, search.
    struct Bar: Decodable, Equatable {
        struct Item: Decodable, Equatable {
            let icon: String
            let x, y, w, h, size: CGFloat
            let on, dim, dot: Bool
            let badge: Int
            let tip, text, keys: String
        }
        let id: String
        let x, y, w, h, r, zoom: CGFloat
        let accent: UInt32
        let items: [Item]
    }
    let panes: [Pane]
    let bars: [Bar]
    let dock: Dock?
    let palette: PaletteScene?
}

/// Covers the window without taking clicks meant for the interface.
private final class Through: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        return hit === self ? nil : hit
    }
}

@available(macOS 26, *)
private final class GlassSpace: NSGlassEffectContainerView {
    override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        return hit === self || hit is Through ? nil : hit
    }
}

@MainActor private final class Glass {
    static let shared = Glass()
    private var panes: [String: NSView] = [:]
    private var dock: (view: NSView, bar: DockBar)?
    private var bars: [String: (view: NSView, bar: GlassBar)] = [:]
    private var palette: (view: NSView, bar: PaletteView)?

    /// Liquid Glass on macOS 26, blur before it.
    private func pane(reading: Bool = false) -> NSView {
        if #available(macOS 26, *) {
            let g = NSGlassEffectView()
            // The clear kind: posts bend and shine through instead of darkening. Over plain areas it
            // all but vanishes, so the bars on it draw a rim (`Rim`).
            // Lists of words get the regular kind, which quiets what's behind them.
            g.style = reading ? .regular : .clear
            return g
        }
        let v = NSVisualEffectView()
        v.material = .popover
        v.blendingMode = .withinWindow
        v.state = .active
        v.wantsLayer = true
        v.layer?.masksToBounds = true
        return v
    }

    private func round(_ v: NSView, _ r: CGFloat) {
        if #available(macOS 26, *), let g = v as? NSGlassEffectView { g.cornerRadius = r } else { v.layer?.cornerRadius = r }
    }

    /// All floating glass lives in one container, which looks at what's underneath once for all of
    /// it instead of once per piece.
    private var over: (outer: NSView, inner: NSView)?

    private func layer(in host: NSView) -> NSView {
        if let over, over.outer.superview === host { return over.inner }
        let inner = Through(frame: host.bounds), outer: NSView
        if #available(macOS 26, *) {
            let c = GlassSpace(frame: host.bounds)
            c.spacing = 0
            c.contentView = inner
            outer = c
        } else {
            outer = Through(frame: host.bounds)
            outer.addSubview(inner)
        }
        for v in [outer, inner] { v.autoresizingMask = [.width, .height] }
        host.addSubview(outer, positioned: .above, relativeTo: nil)
        over = (outer, inner)
        return inner
    }

    /// Glass over the interface with `bar` on it, so what's under it scrolls and bends.
    private func float(_ bar: NSView, in host: NSView, reading: Bool = false) -> NSView {
        let v = pane(reading: reading)
        if #available(macOS 26, *), let g = v as? NSGlassEffectView {
            g.contentView = bar
        } else {
            bar.autoresizingMask = [.width, .height]
            bar.frame = v.bounds
            v.addSubview(bar)
        }
        layer(in: host).addSubview(v)
        return v
    }

    private func search(_ p: PaletteScene?, in host: NSView) {
        guard let p else {
            guard let old = palette else { return }
            palette = nil
            // Typing goes back to the interface.
            if let page = host.subviews.first(where: { $0.acceptsFirstResponder && $0 !== old.view }) { host.window?.makeFirstResponder(page) }
            old.view.removeFromSuperview()
            return
        }
        let to = place(p.x, p.y, p.w, p.h, in: host)
        if palette == nil {
            let bar = PaletteView()
            let view = float(bar, in: host, reading: true)
            palette = (view, bar)
            view.frame = to
            arrive(view)
        } else {
            palette!.view.frame = to
        }
        round(palette!.view, 20 * p.zoom)
        palette!.bar.set(p)
    }

    func show(_ scene: Scene) {
        guard let host = content() else { return }
        // Moves with the window's own redraw, never by itself.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        for (id, v) in panes where !scene.panes.contains(where: { $0.id == id }) {
            v.removeFromSuperview()
            panes[id] = nil
        }
        for p in scene.panes {
            let v = panes[p.id] ?? pane()
            v.frame = place(p.x, p.y, p.w, p.h, in: host)
            round(v, p.r)
            if panes[p.id] == nil {
                panes[p.id] = v
                // Under the interface, over the window's blur.
                let blur = host.subviews.first { $0 is NSVisualEffectView && !panes.values.contains($0) }
                host.addSubview(v, positioned: blur == nil ? .below : .above, relativeTo: blur)
            }
        }
        for (id, b) in bars where !scene.bars.contains(where: { $0.id == id }) {
            b.view.removeFromSuperview()
            bars[id] = nil
        }
        for b in scene.bars {
            if bars[b.id] == nil {
                let bar = GlassBar(b.id)
                bars[b.id] = (float(bar, in: host), bar)
            }
            let (view, bar) = bars[b.id]!
            view.frame = place(b.x, b.y, b.w, b.h, in: host)
            round(view, b.r)
            bar.set(b)
        }
        search(scene.palette, in: host)
        guard let d = scene.dock else {
            dock?.view.removeFromSuperview()
            dock = nil
            return
        }
        if dock == nil {
            let bar = DockBar()
            dock = (float(bar, in: host), bar)
        }
        dock!.view.frame = place(d.x, d.y, d.w, d.h, in: host)
        round(dock!.view, d.h / 2)
        dock!.bar.set(d)
    }
}

/// Slide `v` to `to` on a spring with no bounce, from wherever it is on screen right now. Explicit,
/// so it runs although moving glass switches AppKit's own animations off.
@MainActor func glide(_ v: NSView, to: NSRect, animated: Bool = true) {
    guard v.frame != to else { return }
    let from = v.layer?.presentation()?.position ?? v.layer?.position
    v.frame = to
    guard animated, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let layer = v.layer, let from else { return }
    let s = CASpringAnimation(keyPath: "position")
    s.fromValue = from
    s.toValue = layer.position
    s.mass = 1
    s.stiffness = 420
    s.damping = 38
    s.duration = s.settlingDuration
    layer.add(s, forKey: "glide")
}

/// Fade and settle in.
@MainActor private func arrive(_ v: NSView) {
    guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let layer = v.layer else { return }
    let fade = CABasicAnimation(keyPath: "opacity")
    fade.fromValue = 0
    fade.duration = 0.14
    layer.add(fade, forKey: "fade")
    let rise = CASpringAnimation(keyPath: "transform.translation.y")
    rise.fromValue = v.isFlipped ? -10 : 10
    rise.toValue = 0
    rise.stiffness = 420
    rise.damping = 34
    rise.duration = rise.settlingDuration
    layer.add(rise, forKey: "rise")
}

private func color(_ rgb: UInt32) -> NSColor {
    NSColor(srgbRed: CGFloat(rgb >> 16 & 255) / 255, green: CGFloat(rgb >> 8 & 255) / 255, blue: CGFloat(rgb & 255) / 255, alpha: 1)
}

/// taqueria's icons (SVG), kept as templates so they take the glass' own light or dark ink.
@MainActor private var icons: [String: NSImage] = [:]
@MainActor func glassIcon(_ name: String) -> NSImage? { icons[name] }

@_cdecl("taq_icon") func taq_icon(_ name: UnsafePointer<CChar>, _ svg: UnsafePointer<CChar>) {
    let name = String(cString: name), data = Data(String(cString: svg).replacingOccurrences(of: "currentColor", with: "#000").utf8)
    let keep: @MainActor () -> Void = {
        let image = NSImage(data: data)
        image?.isTemplate = true
        icons[name] = image
    }
    // At once when it can be: the bar that needs it is drawn right after.
    if Thread.isMainThread { MainActor.assumeIsolated(keep) } else { onMain(keep) }
}

/// The edge of a piece of glass, lit from above: keeps its shape where nothing is under it to bend.
final class Rim: CAGradientLayer {
    private let line = CAShapeLayer()

    override init() {
        super.init()
        startPoint = CGPoint(x: 0.3, y: 0)
        endPoint = CGPoint(x: 0.7, y: 1)
        locations = [0, 0.35, 0.7, 1]
        line.fillColor = nil
        line.strokeColor = NSColor.black.cgColor
        line.lineWidth = 1.2
        mask = line
        zPosition = 10
    }

    override init(layer: Any) { super.init(layer: layer) }
    required init?(coder: NSCoder) { nil }

    func fit(_ bounds: CGRect, radius: CGFloat, dark: Bool) {
        frame = bounds
        line.frame = bounds
        let r = min(radius, bounds.height / 2, bounds.width / 2)
        line.path = CGPath(roundedRect: bounds.insetBy(dx: 0.6, dy: 0.6), cornerWidth: max(r - 0.6, 0), cornerHeight: max(r - 0.6, 0), transform: nil)
        let light: [CGFloat] = dark ? [0.55, 0.14, 0.10, 0.34] : [0.95, 0.45, 0.35, 0.8]
        colors = light.map { NSColor(white: 1, alpha: $0).cgColor }
    }
}

/// What's drawn on clear glass: its rim, a breath of light, and a soft shadow behind icons and
/// words so they read over any photo.
@MainActor class OnGlass: NSView {
    private let rim = Rim(), breath = CALayer()
    private var radius: CGFloat = 0

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { deepHit(point) == nil ? nil : self }
    /// What AppKit itself would hit, children included.
    final func deepHit(_ point: NSPoint) -> NSView? { super.hitTest(point) }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.addSublayer(breath)
        layer?.addSublayer(rim)
    }

    required init?(coder: NSCoder) { nil }

    func edge(_ r: CGFloat) {
        radius = r
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let dark = effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        breath.frame = bounds
        breath.cornerRadius = min(radius, bounds.height / 2, bounds.width / 2)
        breath.backgroundColor = NSColor(white: dark ? 0.12 : 1, alpha: dark ? 0.16 : 0.22).cgColor
        rim.fit(bounds, radius: radius, dark: dark)
        CATransaction.commit()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsLayout = true
    }

    static func lift(_ v: NSView) {
        v.wantsLayer = true
        v.shadow = NSShadow()
        v.layer?.shadowColor = NSColor.black.cgColor
        v.layer?.shadowOpacity = 0.45
        v.layer?.shadowRadius = 2.5
        v.layer?.shadowOffset = .zero
        // Drawn once and kept: a live shadow is redone for every frame that moves under the glass.
        v.layer?.shouldRasterize = true
        v.layer?.rasterizationScale = NSScreen.main?.backingScaleFactor ?? 2
    }
}

/// Buttons on one piece of glass.
@MainActor private final class GlassBar: OnGlass {
    private let id: String
    private let pill = NSView()
    private var cells: [Cell] = []
    private var shown: Scene.Bar?
    private var tracking: NSTrackingArea?
    private var hovered: Int? { didSet { if hovered != oldValue { cells.enumerated().forEach { $1.hover($0 == hovered) } } } }

    init(_ id: String) {
        self.id = id
        super.init()
        pill.wantsLayer = true
        addSubview(pill)
    }

    required init?(coder: NSCoder) { nil }

    @MainActor final class Cell: NSView {
        private let icon = NSImageView(), badge = NSTextField(labelWithString: ""), label = NSTextField(labelWithString: ""), keys = NSTextField(labelWithString: "")
        private let wash = CALayer()
        override var isFlipped: Bool { true }

        init() {
            super.init(frame: .zero)
            wantsLayer = true
            layer?.addSublayer(wash)
            badge.wantsLayer = true
            badge.alignment = .center
            badge.textColor = .white
            icon.imageScaling = .scaleProportionallyUpOrDown
            [icon, label, keys, badge].forEach(addSubview)
            [icon, label, keys].forEach(OnGlass.lift)
            setAccessibilityElement(true)
            setAccessibilityRole(.button)
        }

        required init?(coder: NSCoder) { nil }

        func hover(_ on: Bool) { wash.opacity = on ? 1 : 0 }

        func set(_ i: Scene.Bar.Item, zoom z: CGFloat, accent: NSColor, round: CGFloat) {
            frame = NSRect(x: i.x, y: i.y, width: i.w, height: i.h)
            wash.frame = bounds
            wash.cornerRadius = round
            wash.cornerCurve = .continuous
            wash.backgroundColor = NSColor(white: 0.5, alpha: 0.18).cgColor
            wash.opacity = 0
            icon.image = icons[i.icon]
            icon.contentTintColor = .labelColor
            alphaValue = i.dim ? 0.35 : 1
            let text = !i.text.isEmpty
            icon.frame = NSRect(x: text ? 11 * z : (i.w - i.size) / 2, y: (i.h - i.size) / 2, width: i.size, height: i.size)
            label.isHidden = !text
            keys.isHidden = i.keys.isEmpty
            if text {
                label.stringValue = i.text
                label.font = NSFont(name: "DMSansTaqueria-Medium", size: 13 * z) ?? .systemFont(ofSize: 13 * z, weight: .medium)
                label.textColor = .labelColor
                label.sizeToFit()
                label.setFrameOrigin(NSPoint(x: icon.frame.maxX + 8 * z, y: (i.h - label.frame.height) / 2))
                keys.stringValue = i.keys
                keys.font = .systemFont(ofSize: 11 * z, weight: .medium)
                keys.textColor = .secondaryLabelColor
                keys.sizeToFit()
                keys.setFrameOrigin(NSPoint(x: i.w - keys.frame.width - 12 * z, y: (i.h - keys.frame.height) / 2))
            }
            badge.isHidden = i.badge == 0 && !i.dot
            badge.layer?.backgroundColor = accent.cgColor
            if i.badge > 0 {
                badge.stringValue = i.badge > 99 ? "99+" : String(i.badge)
                badge.font = .systemFont(ofSize: 10 * z, weight: .bold)
                badge.sizeToFit()
                let w = max(16 * z, badge.frame.width + 4 * z)
                badge.frame = NSRect(x: i.w - w + 1 * z, y: 1 * z, width: w, height: 15 * z)
                badge.layer?.cornerRadius = 7.5 * z
            } else if i.dot {
                badge.stringValue = ""
                badge.frame = NSRect(x: i.w - 14 * z, y: 7 * z, width: 7 * z, height: 7 * z)
                badge.layer?.cornerRadius = 3.5 * z
            }
            toolTip = i.tip.isEmpty ? nil : i.tip
            setAccessibilityLabel(i.tip.isEmpty ? i.text : i.tip)
            setAccessibilitySelected(i.on)
        }
    }

    func set(_ b: Scene.Bar) {
        guard b != shown else { return }
        let first = shown == nil
        shown = b
        while cells.count < b.items.count {
            cells.append(Cell())
            addSubview(cells.last!)
        }
        while cells.count > b.items.count { cells.removeLast().removeFromSuperview() }
        let accent = color(b.accent), corner = b.items.first.map { min($0.w, $0.h) / 2 } ?? 0
        for (cell, item) in zip(cells, b.items) { cell.set(item, zoom: b.zoom, accent: accent, round: corner) }
        cells.enumerated().forEach { $1.hover($0 == hovered) }
        edge(b.r)
        // The marker slides to the page you picked.
        pill.layer?.cornerRadius = corner
        pill.layer?.cornerCurve = .continuous
        pill.layer?.backgroundColor = accent.withAlphaComponent(0.42).cgColor
        guard let at = b.items.first(where: \.on) else {
            pill.isHidden = true
            return
        }
        let to = NSRect(x: at.x, y: at.y, width: at.w, height: at.h)
        glide(pill, to: to, animated: !first && !pill.isHidden)
        pill.isHidden = false
    }

    private func item(at event: NSEvent) -> Int? {
        let p = convert(event.locationInWindow, from: nil)
        return cells.firstIndex { $0.frame.contains(p) }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        tracking = NSTrackingArea(rect: bounds, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp], owner: self)
        addTrackingArea(tracking!)
    }

    override func mouseMoved(with event: NSEvent) { hovered = item(at: event) }
    override func mouseEntered(with event: NSEvent) { hovered = item(at: event) }
    override func mouseExited(with event: NSEvent) { hovered = nil }
    override func mouseDown(with event: NSEvent) {}
    override func rightMouseDown(with event: NSEvent) {}
    override func mouseUp(with event: NSEvent) {
        guard let i = item(at: event), shown?.items[i].dim != true else { return }
        taqr_bar(id, Int32(i))
    }
}

/// The floating Messages button: paper plane, unread count, name, recent faces.
@MainActor private final class DockBar: OnGlass {
    private let icon = NSImageView(), title = NSTextField(labelWithString: "Messages"), badge = NSTextField(labelWithString: "")
    private var faces: [NSImageView] = []
    private var shown: Scene.Dock?

    override init() {
        super.init()
        badge.alignment = .center
        badge.wantsLayer = true
        badge.textColor = .white
        [icon, title, badge].forEach(addSubview)
        [icon, title].forEach(OnGlass.lift)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel("Messages")
    }

    required init?(coder: NSCoder) { nil }

    func set(_ d: Scene.Dock) {
        guard d != shown else { return }
        let old = shown
        shown = d
        let z = d.zoom, mid = d.h / 2
        edge(d.h / 2)
        icon.image = NSImage(systemSymbolName: "paperplane", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: 16 * z, weight: .medium))
        icon.contentTintColor = .labelColor
        icon.frame = NSRect(x: 16 * z, y: mid - 11 * z, width: 22 * z, height: 22 * z)
        title.font = NSFont(name: "DMSansTaqueria-SemiBold", size: 14 * z) ?? .systemFont(ofSize: 14 * z, weight: .semibold)
        title.textColor = .labelColor
        title.sizeToFit()
        title.setFrameOrigin(NSPoint(x: 48 * z, y: mid - title.frame.height / 2))
        badge.isHidden = d.unread == 0
        badge.stringValue = d.unread > 99 ? "99+" : String(d.unread)
        badge.font = .systemFont(ofSize: 10.5 * z, weight: .bold)
        badge.sizeToFit()
        let w = max(17 * z, badge.frame.width + 4 * z)
        badge.frame = NSRect(x: 30 * z, y: mid - 17 * z, width: w, height: 16 * z)
        badge.layer?.cornerRadius = 8 * z
        badge.layer?.backgroundColor = color(d.accent).cgColor
        setAccessibilityValue(d.unread == 0 ? nil : "\(d.unread) unread")
        if old?.faces != d.faces || old?.zoom != z || old?.w != d.w {
            faces.forEach { $0.removeFromSuperview() }
            let size = 26 * z
            faces = d.faces.enumerated().map { i, face in
                let v = NSImageView(frame: NSRect(x: d.w - 14 * z - size - CGFloat(d.faces.count - 1 - i) * (size - 7 * z), y: mid - size / 2, width: size, height: size))
                v.wantsLayer = true
                v.layer?.cornerRadius = size / 2
                v.layer?.masksToBounds = true
                v.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
                v.imageScaling = .scaleAxesIndependently
                v.image = face.file.isEmpty ? nil : NSImage(contentsOfFile: face.file)
                v.toolTip = face.name
                if v.image == nil {
                    let t = NSTextField(labelWithString: face.initials)
                    t.font = .systemFont(ofSize: 9.5 * z, weight: .semibold)
                    t.textColor = .secondaryLabelColor
                    t.sizeToFit()
                    t.setFrameOrigin(NSPoint(x: (size - t.frame.width) / 2, y: (size - t.frame.height) / 2))
                    v.addSubview(t)
                }
                addSubview(v)
                return v
            }
        }
    }

    override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }
    override func mouseDown(with event: NSEvent) {}
    override func rightMouseDown(with event: NSEvent) {}
    override func mouseUp(with event: NSEvent) {
        let p = convert(event.locationInWindow, from: nil)
        guard bounds.contains(p) else { return }
        // The last face is on top where two overlap.
        taqr_dock(Int32(faces.lastIndex { $0.frame.contains(p) } ?? -1))
    }
    override func accessibilityPerformPress() -> Bool {
        taqr_dock(-1)
        return true
    }
}

@_cdecl("taq_glass") func taq_glass(_ json: UnsafePointer<CChar>) {
    guard let scene: Scene = decode(json) else { return }
    if Thread.isMainThread { MainActor.assumeIsolated { Glass.shared.show(scene) } } else { onMain { Glass.shared.show(scene) } }
}

@_cdecl("taq_liquid") func taq_liquid() -> Bool {
    if #available(macOS 26, *) { return true }
    return false
}

// MARK: Spotlight

private struct Contact: Decodable { let id, name, username, file: String }

/// Clicking a Spotlight result reaches the app's delegate, which is GPUI's: give it the method.
@MainActor private func listenForSpotlight() {
    guard let delegate = NSApp.delegate, let cls = object_getClass(delegate) else { return }
    let selector = NSSelectorFromString("application:continueUserActivity:restorationHandler:")
    let block: @convention(block) (AnyObject, NSApplication, NSUserActivity, AnyObject) -> Bool = { _, _, activity, _ in
        guard activity.activityType == CSSearchableItemActionType, let id = activity.userInfo?[CSSearchableItemActivityIdentifier] as? String else { return false }
        taqr_toast(id, nil)
        return true
    }
    if class_addMethod(cls, selector, imp_implementationWithBlock(block), "B@:@@@?") {
        // AppKit asks a delegate what it can do when it's set.
        NSApp.delegate = delegate
    }
}

@_cdecl("taq_spotlight_listen") func taq_spotlight_listen() {
    if Thread.isMainThread { MainActor.assumeIsolated { listenForSpotlight() } } else { onMain { listenForSpotlight() } }
}

/// Replace what Spotlight knows with these chats: names and pictures only, never messages.
@_cdecl("taq_spotlight") func taq_spotlight(_ json: UnsafePointer<CChar>) {
    let people: [Contact] = decode(json) ?? []
    guard Bundle.main.bundleIdentifier != nil, CSSearchableIndex.isIndexingAvailable() else { return }
    let items = people.map { p in
        let a = CSSearchableItemAttributeSet(contentType: .contact)
        a.title = p.name
        a.displayName = p.name
        a.alternateNames = [p.username, "@" + p.username]
        a.contentDescription = p.username.isEmpty || p.username == p.name ? "Message on Instagram" : "@\(p.username) · Message on Instagram"
        a.keywords = ["message", "instagram", "taqueria", "chat", p.username]
        if !p.file.isEmpty { a.thumbnailData = try? Data(contentsOf: URL(fileURLWithPath: p.file)) }
        let item = CSSearchableItem(uniqueIdentifier: p.id, domainIdentifier: "chats", attributeSet: a)
        item.expirationDate = .distantFuture
        return item
    }
    let index = CSSearchableIndex.default()
    index.deleteSearchableItems(withDomainIdentifiers: ["chats"]) { _ in
        if !items.isEmpty { index.indexSearchableItems(items) { if let e = $0 { fputs("[spotlight] \(e.localizedDescription)\n", stderr) } } }
    }
}
