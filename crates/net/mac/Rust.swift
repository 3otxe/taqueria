import Foundation

// What Swift calls in Rust (src/mac/ffi.rs).
@_silgen_name("taqr_message") func taqr_message(_ view: UInt8, _ json: Bool, _ text: UnsafePointer<CChar>)
@_silgen_name("taqr_navigated") func taqr_navigated(_ view: UInt8, _ ok: Bool)
@_silgen_name("taqr_crashed") func taqr_crashed(_ view: UInt8)
@_silgen_name("taqr_login_closed") func taqr_login_closed()
@_silgen_name("taqr_script") func taqr_script(_ view: UInt8) -> UnsafeMutablePointer<CChar>?
@_silgen_name("taqr_free") func taqr_free(_ s: UnsafeMutablePointer<CChar>?)
@_silgen_name("taqr_frame") func taqr_frame(_ ctx: UInt, _ width: UInt32, _ height: UInt32, _ stride: Int, _ bgra: UnsafePointer<UInt8>)
@_silgen_name("taqr_player_gone") func taqr_player_gone(_ ctx: UInt)
@_silgen_name("taqr_theme_changed") func taqr_theme_changed()
@_silgen_name("taqr_tray") func taqr_tray(_ event: Int32)
@_silgen_name("taqr_toast") func taqr_toast(_ tag: UnsafePointer<CChar>, _ reply: UnsafePointer<CChar>?)

func onMain(_ f: @escaping @MainActor () -> Void) {
    DispatchQueue.main.async { MainActor.assumeIsolated(f) }
}

/// Bytes Rust frees with `free`.
func handOver(_ data: Data, _ len: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    guard let out = malloc(max(data.count, 1))?.assumingMemoryBound(to: UInt8.self) else { return nil }
    data.copyBytes(to: out, count: data.count)
    len.pointee = data.count
    return out
}

@_cdecl("taq_run_js") func taq_run_js(_ view: UInt8, _ js: UnsafePointer<CChar>) {
    let js = String(cString: js)
    onMain { Web.shared.run(js, in: view) }
}

@_cdecl("taq_navigate") func taq_navigate(_ view: UInt8, _ url: UnsafePointer<CChar>) {
    let url = String(cString: url)
    onMain { Web.shared.open(url, in: view) }
}

@_cdecl("taq_login") func taq_login(_ show: Bool) {
    onMain { Web.shared.showLogin(show) }
}

/// `ids`: UUIDs separated by spaces, this account's first.
@_cdecl("taq_stores") func taq_stores(_ ids: UnsafePointer<CChar>) {
    let ids = String(cString: ids).split(separator: " ").compactMap { UUID(uuidString: String($0)) }
    guard let mine = ids.first else { return }
    onMain { Web.shared.use(store: mine, keep: Set(ids)) }
}

@_cdecl("taq_uuid") func taq_uuid(_ len: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    handOver(Data(UUID().uuidString.utf8), len)
}

@_cdecl("taq_http") func taq_http(_ url: UnsafePointer<CChar>, _ accept: UnsafePointer<CChar>, _ max: Int, _ len: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>? {
    Downloads.get(String(cString: url), accept: String(cString: accept), max: max).flatMap { handOver($0, len) }
}

/// Downloads without cookies. Rust checks the host; redirects are refused, so it can't change.
final class Downloads: NSObject, URLSessionTaskDelegate {
    static let shared = Downloads()

    private lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.httpShouldSetCookies = false
        c.httpCookieAcceptPolicy = .never
        // The app has its own caches.
        c.urlCache = nil
        c.timeoutIntervalForRequest = 25
        return URLSession(configuration: c, delegate: self, delegateQueue: nil)
    }()

    override init() {
        super.init()
        _ = session
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }

    /// Blocks: worker threads only.
    static func get(_ string: String, accept: String, max: Int) -> Data? {
        guard let url = URL(string: string), url.scheme == "https" else { return nil }
        var request = URLRequest(url: url)
        request.setValue(accept, forHTTPHeaderField: "Accept")
        final class Box: @unchecked Sendable { var data: Data? }
        let (box, done) = (Box(), DispatchSemaphore(value: 0))
        shared.session.dataTask(with: request) { data, response, _ in
            if (response as? HTTPURLResponse)?.statusCode == 200, let data, data.count <= max { box.data = data }
            done.signal()
        }.resume()
        done.wait()
        return box.data
    }
}
