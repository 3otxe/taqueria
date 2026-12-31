//! Image and video downloads from Instagram's CDN with Windows' own HTTP stack (WinHTTP). CDN URLs are
//! signed and public, so no cookies are sent; only Instagram's image hosts are allowed. Also
//! taqueria's own update checks and downloads, from GitHub only.

#[cfg(windows)]
use std::sync::OnceLock;

#[cfg(windows)]
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

/// Largest image we accept; feed photos are ~100–400 KB.
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Largest video saved to disk; a 90 s reel is ~10–40 MB, uploaded videos can be much longer.
const MAX_VIDEO: usize = 2 * 1024 * 1024 * 1024;

/// Hosts images may come from (`scontent-*.cdninstagram.com`, `instagram.*.fna.fbcdn.net`, …).
pub fn allowed(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, p)).unwrap_or((rest, ""));
    // cdn.fbsbx.com: voice notes and GIF files.
    let ok = !host.contains([':', '@']) && (host.ends_with(".cdninstagram.com") || host.ends_with(".fbcdn.net") || host == "cdn.fbsbx.com");
    ok.then_some((host, path))
}

#[cfg(windows)]
struct Session(*mut core::ffi::c_void);
// WinHTTP session handles may be shared across threads.
#[cfg(windows)]
unsafe impl Send for Session {}
#[cfg(windows)]
unsafe impl Sync for Session {}

#[cfg(windows)]
fn session() -> Result<&'static Session, String> {
    static S: OnceLock<Session> = OnceLock::new();
    let s = S.get_or_init(|| Session(unsafe { WinHttpOpen(w!("Lumen"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0) }));
    if s.0.is_null() { Err("WinHttpOpen failed".into()) } else { Ok(s) }
}

#[cfg(windows)]
struct Handle(*mut core::ffi::c_void);
#[cfg(windows)]
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Blocking GET of an allowed CDN URL. Call from a worker thread.
pub fn get(url: &str) -> Result<Vec<u8>, String> {
    let (host, path) = allowed(url).ok_or_else(|| "not an Instagram CDN URL".to_owned())?;
    // JPEG decodes everywhere; ask for it rather than HEIC/AVIF.
    fetch(host, path, "Accept: image/jpeg,image/webp;q=0.9,*/*;q=0.5\r\n", MAX_BYTES)
}

/// Blocking download of an allowed CDN URL into `to`, as it arrives, so a long video never sits in
/// memory. `progress` hears the percentage. Call from a worker thread.
pub fn download(url: &str, to: &mut impl std::io::Write, mut progress: impl FnMut(u32)) -> Result<(), String> {
    let (host, path) = allowed(url).ok_or_else(|| "not an Instagram CDN URL".to_owned())?;
    let mut got = 0;
    fetch_into(host, path, "Accept: */*\r\n", MAX_VIDEO, |bytes, total| {
        to.write_all(bytes).map_err(|e| e.to_string())?;
        got += bytes.len();
        if let Some(total) = total.filter(|t| *t > 0) {
            progress((got * 100 / total).min(100) as u32);
        }
        Ok(())
    })
}

/// Blocking GET from GitHub (release info and downloads; WinHTTP follows GitHub's redirect to its
/// download host itself). Call from a worker thread.
pub fn get_github(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("not https")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if !matches!(host, "api.github.com" | "github.com") {
        return Err(format!("{host} isn't GitHub"));
    }
    fetch(host, path, "Accept: application/vnd.github+json, application/octet-stream\r\n", max)
}

fn fetch(host: &str, path: &str, accept: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    fetch_into(host, path, accept, max, |bytes, _| {
        out.extend_from_slice(bytes);
        Ok(())
    })?;
    Ok(out)
}

/// The app's own URLSession does the download on the Mac.
#[cfg(target_os = "macos")]
fn fetch_into(host: &str, path: &str, accept: &str, max: usize, mut each: impl FnMut(&[u8], Option<usize>) -> Result<(), String>) -> Result<(), String> {
    let accept = accept.trim().trim_start_matches("Accept: ");
    let bytes = crate::host::http(&format!("https://{host}/{path}"), accept, max)?;
    each(&bytes, Some(bytes.len()))
}

/// GET, handing over each piece as it arrives with the full length, when the server says it.
#[cfg(windows)]
fn fetch_into(host: &str, path: &str, accept: &str, max: usize, mut each: impl FnMut(&[u8], Option<usize>) -> Result<(), String>) -> Result<(), String> {
    let s = session()?;
    unsafe {
        let conn = Handle(WinHttpConnect(s.0, &HSTRING::from(host), 443, 0));
        if conn.0.is_null() {
            return Err(format!("connect to {host} failed"));
        }
        let object = HSTRING::from(format!("/{path}"));
        let req = Handle(WinHttpOpenRequest(conn.0, w!("GET"), &object, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err("open request failed".into());
        }
        let headers: Vec<u16> = accept.encode_utf16().collect();
        WinHttpSendRequest(req.0, Some(&headers), None, 0, 0, 0).map_err(|e| format!("send: {e}"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("receive: {e}"))?;
        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut _), &mut len, std::ptr::null_mut())
            .map_err(|e| format!("status: {e}"))?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let mut total = 0u32;
        let mut len = 4u32;
        let total = WinHttpQueryHeaders(req.0, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut total as *mut u32 as *mut _), &mut len, std::ptr::null_mut())
            .is_ok()
            .then_some(total as usize);
        let mut got = 0;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read).map_err(|e| format!("read: {e}"))?;
            if read == 0 {
                return if total.is_some_and(|t| got < t) { Err("connection lost".into()) } else { Ok(()) };
            }
            got += read as usize;
            if got > max {
                return Err("response too large".into());
            }
            each(&buf[..read as usize], total)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_instagram_image_hosts() {
        assert_eq!(allowed("https://scontent-ams2-1.cdninstagram.com/v/t51/x.jpg?a=1"), Some(("scontent-ams2-1.cdninstagram.com", "v/t51/x.jpg?a=1")));
        assert!(allowed("https://instagram.ftbs3-1.fna.fbcdn.net/v/a.jpg").is_some());
        for bad in [
            "http://scontent.cdninstagram.com/x.jpg",
            "https://evil.com/cdninstagram.com/x.jpg",
            "https://cdninstagram.com.evil.com/x",
            "https://user@scontent.cdninstagram.com/x",
            "https://scontent.cdninstagram.com:8443/x",
            "https://www.instagram.com/api/v1/",
        ] {
            assert!(allowed(bad).is_none(), "{bad}");
        }
    }
}
