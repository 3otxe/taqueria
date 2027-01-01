import AppKit

// The search window (⌘K) on glass. Rust decides what's listed and what's selected; this draws it,
// takes the typing, and says what happened.

@_silgen_name("taqr_palette") func taqr_palette(_ event: UnsafePointer<CChar>)

struct PaletteScene: Decodable, Equatable {
    struct Row: Decodable, Equatable {
        let title, hint, icon, face, initials: String
        let removable: Bool
    }
    let x, y, w, h, zoom: CGFloat
    /// Counts every time the window opens.
    let opening: Int
    let accent: UInt32
    let selected: Int
    /// Scroll the selection into view (the keyboard moved it).
    let reveal: Bool
    let empty, placeholder, enter: String
    let rows: [Row]
}

@MainActor final class PaletteView: OnGlass, NSTextFieldDelegate {
    private let field = NSTextField(), glass = NSImageView(), scroll = NSScrollView(), list = Rows(), empty = NSTextField(labelWithString: "")
    private let above = NSBox(), below = NSBox(), left = NSTextField(labelWithString: ""), right = NSTextField(labelWithString: "Esc to close")
    private var shown: PaletteScene?

    @MainActor final class Rows: NSView {
        let mark = NSView()
        var cells: [RowView] = []
        override var isFlipped: Bool { true }
    }

    @MainActor final class RowView: NSView {
        let icon = NSImageView(), title = NSTextField(labelWithString: ""), hint = NSTextField(labelWithString: ""), letters = NSTextField(labelWithString: ""), remove = NSButton()
        var index = 0
        private var shown: PaletteScene.Row?
        override var isFlipped: Bool { true }

        init() {
            super.init(frame: .zero)
            icon.wantsLayer = true
            icon.layer?.masksToBounds = true
            for label in [title, hint] { label.lineBreakMode = .byTruncatingTail }
            hint.alignment = .right
            hint.textColor = .secondaryLabelColor
            letters.textColor = .secondaryLabelColor
            letters.alignment = .center
            remove.isBordered = false
            remove.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Remove")
            remove.contentTintColor = .secondaryLabelColor
            remove.target = self
            remove.action = #selector(forget)
            remove.toolTip = "Remove"
            [icon, letters, title, hint, remove].forEach(addSubview)
            setAccessibilityElement(true)
            setAccessibilityRole(.button)
        }

        required init?(coder: NSCoder) { nil }

        @objc private func forget() { send("x\(index)") }

        func set(_ r: PaletteScene.Row, _ i: Int, width: CGFloat, zoom z: CGFloat) {
            index = i
            let h = 40 * z
            frame = NSRect(x: 0, y: CGFloat(i) * h, width: width, height: h)
            remove.isHidden = !r.removable
            remove.frame = NSRect(x: width - 34 * z, y: (h - 24 * z) / 2, width: 24 * z, height: 24 * z)
            let end = r.removable ? width - 40 * z : width - 12 * z
            title.font = NSFont(name: "DMSansTaqueria-Medium", size: 13.5 * z) ?? .systemFont(ofSize: 13.5 * z, weight: .medium)
            hint.font = NSFont(name: "DMSansTaqueria-Regular", size: 12 * z) ?? .systemFont(ofSize: 12 * z)
            title.stringValue = r.title
            hint.stringValue = r.hint
            let hw = min(hint.intrinsicContentSize.width + 4, 220 * z), th = title.intrinsicContentSize.height, hh = hint.intrinsicContentSize.height
            hint.frame = NSRect(x: end - hw, y: (h - hh) / 2, width: hw, height: hh)
            title.frame = NSRect(x: 44 * z, y: (h - th) / 2, width: max(end - hw - 52 * z, 40), height: th)
            guard r != shown else { return }
            shown = r
            setAccessibilityLabel("\(r.title) \(r.hint)")
            let person = r.icon.isEmpty, size = (person ? 24 : 17) * z
            icon.frame = NSRect(x: 22 * z - size / 2, y: (h - size) / 2, width: size, height: size)
            icon.layer?.cornerRadius = person ? size / 2 : 0
            icon.layer?.backgroundColor = person ? NSColor.quaternaryLabelColor.cgColor : nil
            icon.imageScaling = person ? .scaleAxesIndependently : .scaleProportionallyUpOrDown
            icon.image = person ? (r.face.isEmpty ? nil : NSImage(contentsOfFile: r.face)) : glassIcon(r.icon)
            icon.contentTintColor = person ? nil : .labelColor
            letters.isHidden = !person || icon.image != nil
            letters.stringValue = r.initials
            letters.font = .systemFont(ofSize: 9.5 * z, weight: .semibold)
            let lh = letters.intrinsicContentSize.height
            letters.frame = NSRect(x: icon.frame.minX, y: (h - lh) / 2, width: size, height: lh)
        }
    }

    override init() {
        super.init()
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.delegate = self
        field.setAccessibilityLabel("Search")
        glass.contentTintColor = .secondaryLabelColor
        glass.imageScaling = .scaleProportionallyUpOrDown
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.scrollerStyle = .overlay
        scroll.verticalScrollElasticity = .allowed
        scroll.documentView = list
        list.mark.wantsLayer = true
        list.addSubview(list.mark)
        for line in [above, below] { line.boxType = .separator }
        for label in [left, right, empty] { label.textColor = .secondaryLabelColor }
        [glass, field, above, scroll, empty, below, left, right].forEach(addSubview)
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { nil }

    // The field and the list take their own clicks here.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let hit = deepHit(point) else { return nil }
        return hit is NSTextField && hit !== field || hit is NSImageView || hit is RowView || hit is Rows ? self : hit
    }

    func focus() { window?.makeFirstResponder(field) }

    /// The keys that move and choose are taken before anyone else sees them: GPUI's window turns
    /// arrows into characters on their way to a text field that isn't its own.
    private var keys: Any?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let keys { NSEvent.removeMonitor(keys) }
        keys = window == nil ? nil : NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            MainActor.assumeIsolated { self?.took(event) == true } ? nil : event
        }
    }

    private func took(_ e: NSEvent) -> Bool {
        guard e.window === window, let shown else { return false }
        // Composing a character (Japanese, say): those keys belong to the input method.
        if (field.currentEditor() as? NSTextView)?.hasMarkedText() == true { return false }
        let shift = e.modifierFlags.contains(.shift)
        switch e.keyCode {
        case 125: send("m1")
        case 126: send("m-1")
        case 48: send(shift ? "m-1" : "m1")
        case 121: send("m10")
        case 116: send("m-10")
        case 36, 76: send((shift ? "E" : "e") + String(shown.selected))
        case 53: send("c")
        // ⌘K again closes it.
        case 40 where e.modifierFlags.contains(.command): send("c")
        default: return false
        }
        return true
    }

    func set(_ p: PaletteScene) {
        guard p != shown else { return }
        let opened = shown?.opening != p.opening, z = p.zoom, old = shown
        shown = p
        edge(20 * z)
        let font = { (s: CGFloat) in NSFont(name: "DMSansTaqueria-Regular", size: s * z) ?? .systemFont(ofSize: s * z) }
        if opened {
            field.stringValue = ""
            field.font = font(16)
            field.placeholderAttributedString = NSAttributedString(string: p.placeholder, attributes: [.font: font(16), .foregroundColor: NSColor.secondaryLabelColor])
        }
        glass.image = glassIcon("search")
        glass.frame = NSRect(x: 18 * z, y: 17 * z, width: 18 * z, height: 18 * z)
        let fh = field.intrinsicContentSize.height
        field.frame = NSRect(x: 46 * z, y: (52 * z - fh) / 2, width: p.w - 62 * z, height: fh)
        above.frame = NSRect(x: 0, y: 52 * z, width: p.w, height: 1)
        let foot = 32 * z, body = p.h - 52 * z - foot
        scroll.frame = NSRect(x: 6 * z, y: 52 * z + 6 * z, width: p.w - 12 * z, height: max(body - 12 * z, 0))
        below.frame = NSRect(x: 0, y: p.h - foot, width: p.w, height: 1)
        for (label, text) in [(left, "↑↓ to move     \(p.enter)"), (right, "Esc to close")] {
            label.font = font(12)
            label.stringValue = text
            label.sizeToFit()
        }
        left.setFrameOrigin(NSPoint(x: 16 * z, y: p.h - foot + (foot - left.frame.height) / 2))
        right.setFrameOrigin(NSPoint(x: p.w - right.frame.width - 16 * z, y: left.frame.minY))
        empty.isHidden = !p.rows.isEmpty
        empty.stringValue = p.empty
        empty.font = font(13.5)
        empty.sizeToFit()
        empty.setFrameOrigin(NSPoint(x: 20 * z, y: 52 * z + 18 * z))
        // Rows
        let row = 40 * z, width = scroll.frame.width
        list.frame = NSRect(x: 0, y: 0, width: width, height: max(CGFloat(p.rows.count) * row, scroll.frame.height))
        while list.cells.count < p.rows.count {
            list.cells.append(RowView())
            list.addSubview(list.cells.last!)
        }
        while list.cells.count > p.rows.count { list.cells.removeLast().removeFromSuperview() }
        for (i, r) in p.rows.enumerated() { list.cells[i].set(r, i, width: width, zoom: z) }
        if old?.rows != p.rows { list.scroll(.zero) }
        // The marker glides to the selection.
        list.mark.isHidden = p.rows.isEmpty
        list.mark.layer?.cornerRadius = 14 * z
        list.mark.layer?.cornerCurve = .continuous
        list.mark.layer?.backgroundColor = NSColor(white: 0.55, alpha: 0.26).cgColor
        let at = NSRect(x: 0, y: CGFloat(p.selected) * row, width: width, height: row)
        glide(list.mark, to: at, animated: !opened && old?.rows == p.rows)
        if p.reveal { list.scrollToVisible(at) }
        if opened { DispatchQueue.main.async { self.focus() } }
    }

    // MARK: what happened

    func controlTextDidChange(_ n: Notification) { send("q" + field.stringValue) }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        switch command {
        case #selector(NSResponder.moveDown), #selector(NSResponder.insertTab): send("m1")
        case #selector(NSResponder.moveUp), #selector(NSResponder.insertBacktab): send("m-1")
        case #selector(NSResponder.scrollPageDown), #selector(NSResponder.pageDown): send("m10")
        case #selector(NSResponder.scrollPageUp), #selector(NSResponder.pageUp): send("m-10")
        case #selector(NSResponder.insertNewline), #selector(NSResponder.insertLineBreak):
            send((NSEvent.modifierFlags.contains(.shift) ? "E" : "e") + String(shown?.selected ?? 0))
        case #selector(NSResponder.cancelOperation): send("c")
        default: return false
        }
        return true
    }

    private func row(_ event: NSEvent) -> Int? {
        let p = scroll.convert(event.locationInWindow, from: nil)
        guard scroll.bounds.contains(p) else { return nil }
        let at = list.convert(event.locationInWindow, from: nil)
        return list.cells.firstIndex { $0.frame.contains(at) }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseMoved, .activeInActiveApp], owner: self))
    }

    override func mouseMoved(with event: NSEvent) {
        if let i = row(event), i != shown?.selected { send("h\(i)") }
    }

    override func mouseDown(with event: NSEvent) { focus() }
    override func mouseUp(with event: NSEvent) {
        if let i = row(event) { send((event.modifierFlags.contains(.shift) ? "E" : "e") + String(i)) }
    }
}

@MainActor private func send(_ s: String) { taqr_palette(s) }
