// the icns actool makes stops at 256 px, macos 15 needs it bigger: icon.swift <icns> <logo.png>
import AppKit
let a = CommandLine.arguments
let set = FileManager.default.temporaryDirectory.appendingPathComponent("taqueria-\(ProcessInfo.processInfo.processIdentifier).iconset")
func run(_ args: [String]) {
    let p = try! Process.run(URL(fileURLWithPath: "/usr/bin/iconutil"), arguments: args)
    p.waitUntilExit()
    if p.terminationStatus != 0 { exit(p.terminationStatus) }
}
run(["-c", "iconset", a[1], "-o", set.path])
let logo = NSImage(contentsOfFile: a[2])!
for (name, n) in [("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512), ("512x512", 512), ("512x512@2x", 1024)] {
    let r = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: n, pixelsHigh: n, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: r)
    NSGraphicsContext.current!.imageInterpolation = .high
    let k = CGFloat(n) / 1024, s = NSShadow()
    s.shadowOffset = NSSize(width: 0, height: -10 * k)
    s.shadowBlurRadius = 20 * k
    s.shadowColor = NSColor.black.withAlphaComponent(0.3)
    s.set()
    logo.draw(in: NSRect(x: 100 * k, y: 100 * k, width: 824 * k, height: 824 * k))
    try! r.representation(using: .png, properties: [:])!.write(to: set.appendingPathComponent("icon_\(name).png"))
}
run(["-c", "icns", set.path, "-o", a[1]])
try? FileManager.default.removeItem(at: set)
