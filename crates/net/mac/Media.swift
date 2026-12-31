import AVFoundation
import CoreText
import Foundation

/// A playing (or paused) video or sound. Video comes out as BGRA frames of the size asked for.
final class Player: @unchecked Sendable {
    let player: AVPlayer
    private let item: AVPlayerItem
    private let output: AVPlayerItemVideoOutput?
    private let looping: Bool
    private let ctx: UInt
    private let queue = DispatchQueue(label: "taqueria.player", qos: .userInteractive)
    private var timer: DispatchSourceTimer?
    private var shown = false
    private var ending: NSObjectProtocol?

    init(url: URL, width: Int, height: Int, looping: Bool, ctx: UInt) {
        self.looping = looping
        self.ctx = ctx
        item = AVPlayerItem(url: url)
        if width > 0 {
            let o = AVPlayerItemVideoOutput(pixelBufferAttributes: [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                kCVPixelBufferWidthKey as String: width,
                kCVPixelBufferHeightKey as String: height,
            ])
            item.add(o)
            output = o
        } else {
            output = nil
        }
        player = AVPlayer(playerItem: item)
        player.actionAtItemEnd = looping ? .none : .pause
        player.preventsDisplaySleepDuringVideoPlayback = false
        if looping {
            ending = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: item, queue: nil) { [weak self] _ in
                self?.player.seek(to: .zero, toleranceBefore: .zero, toleranceAfter: .zero)
            }
        }
        if output != nil { queue.async { self.watch() } }
    }

    func play() {
        player.play()
        if output != nil { queue.async { self.watch() } }
    }

    func seek(_ ms: UInt64) {
        player.seek(to: CMTime(value: Int64(ms), timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero)
        if output != nil { queue.async { self.shown = false; self.watch() } }
    }

    /// Looks for new frames while there can be any: playing, or no frame shown yet.
    private func watch() {
        guard timer == nil else { return }
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now(), repeating: .microseconds(16_667), leeway: .milliseconds(2))
        t.setEventHandler { [weak self] in self?.tick() }
        timer = t
        t.resume()
    }

    private func tick() {
        guard let output else { return }
        if shown, player.timeControlStatus == .paused || item.status == .failed {
            timer?.cancel()
            timer = nil
            return
        }
        let time = output.itemTime(forHostTime: CACurrentMediaTime())
        guard output.hasNewPixelBuffer(forItemTime: time), let buffer = output.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: nil) else { return }
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(buffer) else { return }
        shown = true
        taqr_frame(ctx, UInt32(CVPixelBufferGetWidth(buffer)), UInt32(CVPixelBufferGetHeight(buffer)), CVPixelBufferGetBytesPerRow(buffer), base.assumingMemoryBound(to: UInt8.self))
    }

    func close() {
        if let ending { NotificationCenter.default.removeObserver(ending) }
        player.pause()
        queue.async {
            self.timer?.cancel()
            self.timer = nil
            self.player.replaceCurrentItem(with: nil)
            // After this no frame can come any more.
            taqr_player_gone(self.ctx)
        }
    }
}

private func player(_ p: UnsafeMutableRawPointer) -> Player { Unmanaged<Player>.fromOpaque(p).takeUnretainedValue() }

@_cdecl("taq_player_new") func taq_player_new(_ url: UnsafePointer<CChar>, _ width: UInt32, _ height: UInt32, _ looping: Bool, _ ctx: UInt) -> UnsafeMutableRawPointer? {
    let string = String(cString: url)
    guard let url = string.hasPrefix("/") ? URL(fileURLWithPath: string) : URL(string: string) else { return nil }
    return Unmanaged.passRetained(Player(url: url, width: Int(width), height: Int(height), looping: looping, ctx: ctx)).toOpaque()
}

@_cdecl("taq_player_close") func taq_player_close(_ p: UnsafeMutableRawPointer) { Unmanaged<Player>.fromOpaque(p).takeRetainedValue().close() }
@_cdecl("taq_player_play") func taq_player_play(_ p: UnsafeMutableRawPointer) { player(p).play() }
@_cdecl("taq_player_pause") func taq_player_pause(_ p: UnsafeMutableRawPointer) { player(p).player.pause() }
@_cdecl("taq_player_playing") func taq_player_playing(_ p: UnsafeMutableRawPointer) -> Bool { player(p).player.timeControlStatus != .paused }
@_cdecl("taq_player_mute") func taq_player_mute(_ p: UnsafeMutableRawPointer, _ on: Bool) { player(p).player.isMuted = on }
@_cdecl("taq_player_muted") func taq_player_muted(_ p: UnsafeMutableRawPointer) -> Bool { player(p).player.isMuted }
@_cdecl("taq_player_volume") func taq_player_volume(_ p: UnsafeMutableRawPointer, _ v: Float) { player(p).player.volume = v }
@_cdecl("taq_player_seek") func taq_player_seek(_ p: UnsafeMutableRawPointer, _ ms: UInt64) { player(p).seek(ms) }
@_cdecl("taq_player_progress") func taq_player_progress(_ p: UnsafeMutableRawPointer, _ position: UnsafeMutablePointer<UInt64>, _ duration: UnsafeMutablePointer<UInt64>) {
    func ms(_ t: CMTime?) -> UInt64 {
        guard let t, t.isNumeric else { return 0 }
        return UInt64(max(0, t.seconds) * 1000)
    }
    position.pointee = ms(player(p).player.currentTime())
    duration.pointee = ms(player(p).player.currentItem?.duration)
}

/// First frame of the video file at `path`, at most `max` px on its long side, tightly packed BGRA.
@_cdecl("taq_thumbnail") func taq_thumbnail(_ path: UnsafePointer<CChar>, _ max: UInt32, _ width: UnsafeMutablePointer<UInt32>, _ height: UnsafeMutablePointer<UInt32>, _ len: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    let generator = AVAssetImageGenerator(asset: AVURLAsset(url: URL(fileURLWithPath: String(cString: path))))
    generator.appliesPreferredTrackTransform = true
    generator.maximumSize = CGSize(width: Int(max), height: Int(max))
    final class Box: @unchecked Sendable { var image: CGImage? }
    let (box, done) = (Box(), DispatchSemaphore(value: 0))
    generator.generateCGImageAsynchronously(for: .zero) { image, _, _ in
        box.image = image
        done.signal()
    }
    done.wait()
    guard let image = box.image, let data = bgra(image.width, image.height, { $0.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height)) }) else { return nil }
    width.pointee = UInt32(image.width)
    height.pointee = UInt32(image.height)
    return handOver(data, len)
}

/// Premultiplied BGRA pixels of whatever `draw` draws.
private func bgra(_ width: Int, _ height: Int, _ draw: (CGContext) -> Void) -> Data? {
    var data = Data(count: width * height * 4)
    let ok = data.withUnsafeMutableBytes { bytes -> Bool in
        guard let c = CGContext(data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else { return false }
        draw(c)
        return true
    }
    return ok ? data : nil
}

/// `emoji` in a `side` × `side` px square from Apple Color Emoji.
@_cdecl("taq_emoji") func taq_emoji(_ emoji: UnsafePointer<CChar>, _ side: UInt32, _ len: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    let side = CGFloat(side)
    let font = CTFontCreateWithName("AppleColorEmoji" as CFString, side * 0.8, nil)
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: String(cString: emoji), attributes: [kCTFontAttributeName as NSAttributedString.Key: font]))
    let data = bgra(Int(side), Int(side)) { c in
        let box = CTLineGetImageBounds(line, c)
        c.textPosition = CGPoint(x: (side - box.width) / 2 - box.minX, y: (side - box.height) / 2 - box.minY)
        CTLineDraw(line, c)
    }
    return data.flatMap { handOver($0, len) }
}

// Voice notes: 16-bit WAV while recording (for the waveform), then M4A.
private nonisolated(unsafe) var recorder: AVAudioRecorder?

/// 0: recording, 1: no microphone access, 2: failed.
@_cdecl("taq_record") func taq_record(_ path: UnsafePointer<CChar>) -> Int32 {
    final class Box: @unchecked Sendable { var ok = false }
    let (box, done) = (Box(), DispatchSemaphore(value: 0))
    AVCaptureDevice.requestAccess(for: .audio) { ok in
        box.ok = ok
        done.signal()
    }
    done.wait()
    guard box.ok else { return 1 }
    let settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 44100, AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false]
    recorder = try? AVAudioRecorder(url: URL(fileURLWithPath: String(cString: path)), settings: settings)
    return recorder?.record() == true ? 0 : 2
}

@_cdecl("taq_record_stop") func taq_record_stop() {
    recorder?.stop()
    recorder = nil
}

@_cdecl("taq_to_m4a") func taq_to_m4a(_ from: UnsafePointer<CChar>, _ to: UnsafePointer<CChar>) -> Bool {
    do {
        let source = try AVAudioFile(forReading: URL(fileURLWithPath: String(cString: from)))
        let format = source.processingFormat
        let out = try AVAudioFile(forWriting: URL(fileURLWithPath: String(cString: to)), settings: [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: format.sampleRate, AVNumberOfChannelsKey: format.channelCount, AVEncoderBitRateKey: 64000])
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 16384) else { return false }
        while source.framePosition < source.length {
            try source.read(into: buffer)
            if buffer.frameLength == 0 { break }
            try out.write(from: buffer)
        }
        return true
    } catch {
        return false
    }
}
