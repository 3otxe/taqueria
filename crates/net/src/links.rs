//! Instagram links from other programs. With the setting on, Windows gives `instagram.com` links
//! to taqueria instead of the browser, and only those: the default browser stays what it is.
//!
//! That needs a package identity, so a tiny package (a manifest and a logo, the exe stays where it
//! is) is registered for this user. Unsigned ones only register while Windows' Developer Mode is on.

use std::{os::windows::ffi::OsStrExt, path::PathBuf};

use windows::{
    Foundation::Uri,
    Management::Deployment::{PackageManager, RegisterPackageOptions},
    System::{Launcher, LauncherOptions},
    Win32::{
        Foundation::{APPMODEL_ERROR_NO_PACKAGE, LPARAM, WPARAM},
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx},
            DataExchange::COPYDATASTRUCT,
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::{
                CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
                PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY, PROCESS_INFORMATION, STARTUPINFOEXW,
                UpdateProcThreadAttribute,
            },
        },
        UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowExW, GetWindowThreadProcessId, HWND_MESSAGE, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA},
    },
};
use windows_core::{HSTRING, PCWSTR, PWSTR, w};

const NAME: &str = "taqueria.links";
const PUBLISHER: &str = "CN=taqueria";
const ARG: &str = "--link";
/// Added when starting again, so that happens once at most.
const AGAIN: &str = "--outside";
/// Marks our `WM_COPYDATA` messages.
const TAG: usize = 0x7461_7131;
const LONGEST: usize = 2048;

/// What a link points at, when taqueria can show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A post or reel by its numeric media id.
    Media { pk: String, reel: bool },
    User(String),
}

/// The path of an `instagram.com` link.
fn path(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let ours = ["instagram.com", "www.instagram.com"].iter().any(|h| host.eq_ignore_ascii_case(h));
    ours.then(|| path.split(['?', '#']).next().unwrap_or(""))
}

pub fn is_instagram(url: &str) -> bool {
    path(url).is_some()
}

pub fn target(url: &str) -> Option<Target> {
    /// Pages of the website, not people.
    const PAGES: [&str; 14] = ["about", "accounts", "ar", "challenge", "developer", "direct", "explore", "legal", "p", "reel", "reels", "share", "stories", "tv"];
    let parts: Vec<&str> = path(url)?.split('/').filter(|p| !p.is_empty()).collect();
    let parts = match parts[..] {
        // `/<name>/reel/<code>/` is the same reel. `/share/reel/<code>/` isn't: that code is another kind.
        [name, _, _] if !PAGES.contains(&name) => &parts[1..],
        _ => &parts[..],
    };
    match *parts {
        [kind @ ("p" | "reel" | "reels" | "tv"), code] => Some(Target::Media { pk: media_id(code)?, reel: kind != "p" }),
        [name] if !PAGES.contains(&name) && name.len() <= 30 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') => Some(Target::User(name.to_lowercase())),
        _ => None,
    }
}

/// A link's code is the media id in base 64. A private account's codes go on with a key after the
/// 11 characters of the id.
fn media_id(code: &str) -> Option<String> {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    if code.len() < 9 {
        return None;
    }
    let digit = |b: u8| ABC.iter().position(|&a| a == b).map(|d| d as u128);
    let id = code.bytes().map(digit).take(11).try_fold(0u128, |n, d| Some(n * 64 + d?))?;
    u64::try_from(id).ok().map(|id| id.to_string())
}

/// The link this process was started with.
pub fn arg() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == ARG).and_then(|i| args.get(i + 1)).filter(|u| u.len() <= LONGEST && is_instagram(u)).cloned()
}

/// Give `url` to the taqueria that's already running; `false` when there's none.
pub fn hand_over(url: &str) -> bool {
    unsafe {
        let Ok(tray) = FindWindowExW(Some(HWND_MESSAGE), None, w!("LumenTray"), None) else { return false };
        // We were launched by the user, so we may hand them the foreground.
        let mut pid = 0u32;
        GetWindowThreadProcessId(tray, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let data = COPYDATASTRUCT { dwData: TAG, cbData: url.len() as u32, lpData: url.as_ptr() as *mut _ };
        let mut took = 0usize;
        SendMessageTimeoutW(tray, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut took));
        took == 1
    }
}

/// The link in a `WM_COPYDATA` message. Any program can send one, so nothing but a link gets through.
pub(crate) fn received(lparam: LPARAM) -> Option<String> {
    // SAFETY: Windows copied the struct and its bytes into this process for the length of the message.
    let bytes = unsafe {
        let data = (lparam.0 as *const COPYDATASTRUCT).as_ref()?;
        if data.dwData != TAG || data.lpData.is_null() || data.cbData as usize > LONGEST {
            return None;
        }
        std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
    };
    std::str::from_utf8(bytes).ok().filter(|u| is_instagram(u)).map(str::to_owned)
}

/// Windows starts us inside the package for a link, and in there the app's notifications and
/// taskbar button would belong to the package. So start again outside it; `false` when we already are.
pub fn leave_package(url: &str) -> bool {
    let mut n = 0u32;
    if std::env::args().any(|a| a == AGAIN) || unsafe { GetCurrentPackageFullName(&mut n, None) } == APPMODEL_ERROR_NO_PACKAGE {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    // `is_instagram` links can still hold a quote; as %22 it's the same link.
    let mut line: Vec<u16> = std::ffi::OsStr::new("\"").encode_wide().chain(exe.as_os_str().encode_wide()).chain(format!("\" {AGAIN} {ARG} \"{}\"", url.replace('"', "%22")).encode_utf16()).chain(Some(0)).collect();
    unsafe {
        let mut size = 0usize;
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
        let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
        if InitializeProcThreadAttributeList(Some(list), 1, None, &mut size).is_err() {
            return false;
        }
        // PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_ENABLE_PROCESS_TREE
        let policy = 1u32;
        let set = UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY as usize, Some(&policy as *const _ as *const _), size_of_val(&policy), None, None);
        let mut start = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        let mut info = PROCESS_INFORMATION::default();
        let ok = set.is_ok() && CreateProcessW(PCWSTR::null(), Some(PWSTR(line.as_mut_ptr())), None, None, false, EXTENDED_STARTUPINFO_PRESENT, None, PCWSTR::null(), &start.StartupInfo, &mut info).is_ok();
        DeleteProcThreadAttributeList(list);
        if ok {
            let _ = AllowSetForegroundWindow(info.dwProcessId);
            let _ = windows::Win32::Foundation::CloseHandle(info.hThread);
            let _ = windows::Win32::Foundation::CloseHandle(info.hProcess);
        }
        ok
    }
}

/// Open `url` in the browser even while taqueria takes Instagram links. Blocking.
pub fn open_browser(url: &str) -> Result<(), String> {
    let go = || -> windows_core::Result<bool> {
        let options = LauncherOptions::new()?;
        options.SetIgnoreAppUriHandlers(true)?;
        Launcher::LaunchUriWithOptionsAsync(&Uri::CreateUri(&HSTRING::from(url))?, &options)?.join()
    };
    com();
    match go() {
        Ok(true) => Ok(()),
        Ok(false) => Err("Windows didn't open it".into()),
        Err(e) => Err(e.message()),
    }
}

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Whether Windows takes our package: it isn't signed, so only in Developer Mode.
pub fn available() -> bool {
    let (mut on, mut size) = (0u32, 4u32);
    let key = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock");
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("AllowDevelopmentWithoutDevLicense"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut u32 as *mut _), Some(&mut size)) };
    r.is_ok() && on == 1
}

/// `win32App`: with the other kind, `packagedClassicApp`, what we start stays inside the package.
fn manifest(exe: &str) -> String {
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10" xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3" xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10" xmlns:desktop2="http://schemas.microsoft.com/appx/manifest/desktop/windows10/2" xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities" IgnorableNamespaces="uap uap3 uap10 desktop2 rescap">
  <Identity Name="{NAME}" Publisher="{PUBLISHER}" Version="1.0.0.0" ProcessorArchitecture="neutral"/>
  <Properties><DisplayName>taqueria</DisplayName><PublisherDisplayName>taqueria</PublisherDisplayName><Logo>logo.png</Logo><uap10:AllowExternalContent>true</uap10:AllowExternalContent></Properties>
  <Resources><Resource Language="en-us"/></Resources>
  <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0"/></Dependencies>
  <Capabilities><rescap:Capability Name="runFullTrust"/></Capabilities>
  <Applications><Application Id="App" Executable="{exe}" uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App">
    <uap:VisualElements DisplayName="taqueria" Description="taqueria" BackgroundColor="transparent" Square150x150Logo="logo.png" Square44x44Logo="logo.png" AppListEntry="none"/>
    <Extensions><uap3:Extension Category="windows.appUriHandler"><uap3:AppUriHandler desktop2:Parameters="{ARG} %1"><uap3:Host Name="www.instagram.com"/><uap3:Host Name="instagram.com"/></uap3:AppUriHandler></uap3:Extension></Extensions>
  </Application></Applications>
</Package>
"#
    )
}

/// Offer taqueria for Instagram links. Windows asks once, on the first link. Blocking.
pub fn register() -> Result<(), String> {
    const LOGO: &[u8] = include_bytes!("../../../assets/brand/logo.png");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (Some(dir), Some(name)) = (exe.parent(), exe.file_name()) else { return Err("no program folder".into()) };
    let local = std::env::var_os("LOCALAPPDATA").ok_or("no local app data folder")?;
    let home = PathBuf::from(local).join("Lumen").join("links");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    std::fs::write(home.join("logo.png"), LOGO).map_err(|e| e.to_string())?;
    let file = home.join("AppxManifest.xml");
    std::fs::write(&file, manifest(&name.to_string_lossy())).map_err(|e| e.to_string())?;
    // The same version from another folder doesn't replace the old one.
    unregister()?;
    let go = || -> windows_core::Result<_> {
        let uri = |p: &std::path::Path| Uri::CreateUri(&HSTRING::from(p.as_os_str()));
        let options = RegisterPackageOptions::new()?;
        options.SetDeveloperMode(true)?;
        options.SetExternalLocationUri(&uri(dir)?)?;
        PackageManager::new()?.RegisterPackageByUriAsync(&uri(&file)?, &options)?.join()
    };
    com();
    finished(go())
}

/// Give the links back to the browser. Blocking.
pub fn unregister() -> Result<(), String> {
    com();
    let go = || -> windows_core::Result<_> {
        let all = PackageManager::new()?;
        let ours = all.FindPackagesByUserSecurityIdNamePublisher(&HSTRING::new(), &HSTRING::from(NAME), &HSTRING::from(PUBLISHER))?;
        let ours = ours.into_iter().map(|p| p.Id()?.FullName()).collect::<windows_core::Result<Vec<_>>>()?;
        Ok((all, ours))
    };
    let (all, ours) = go().map_err(|e| e.message())?;
    ours.iter().try_for_each(|name| finished(all.RemovePackageAsync(name).and_then(|r| r.join())))
}

fn finished(r: windows_core::Result<windows::Management::Deployment::DeploymentResult>) -> Result<(), String> {
    let r = r.map_err(|e| e.message())?;
    match r.ExtendedErrorCode() {
        Ok(code) if code.is_err() => Err(r.ErrorText().map(|t| t.to_string()).ok().filter(|t| !t.is_empty()).unwrap_or_else(|| code.message())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_say_what_they_open() {
        let media = |reel| Some(Target::Media { pk: "908540701891980503".into(), reel });
        assert_eq!(target("https://www.instagram.com/reel/ybyPRoQWzX/?igsh=abc%3D%3D"), media(true));
        assert_eq!(target("https://instagram.com/reels/ybyPRoQWzX"), media(true));
        assert_eq!(target("http://www.instagram.com/some.name/reel/ybyPRoQWzX/#x"), media(true));
        assert_eq!(target("https://www.instagram.com/p/ybyPRoQWzX/"), media(false));
        assert_eq!(target("https://www.instagram.com/Some.Name?igsh=x"), Some(Target::User("some.name".into())));
        // These stay with the browser.
        for other in ["", "accounts/login/", "direct/t/1/", "explore/", "reels/", "reels/audio/123/", "share/reel/abcdefghij/", "stories/name/1/", "reel/a b/", "reel/ybyPRoQWz%22/"] {
            assert_eq!(target(&format!("https://www.instagram.com/{other}")), None, "{other}");
        }
        for other in ["https://instagram.com.evil.example/reel/ybyPRoQWzX/", "https://evil.example/www.instagram.com/reel/ybyPRoQWzX", "https://x@evil.example/", "file:///c:/x", "ybyPRoQWzX"] {
            assert!(!is_instagram(other), "{other}");
        }
    }

    #[test]
    fn private_codes_carry_a_key() {
        assert_eq!(media_id("CabcdefghijKEYKEYKEY"), media_id("Cabcdefghij"));
        assert_eq!(media_id("___________"), None);
    }

    #[test]
    fn manifest_names_any_exe() {
        assert!(manifest("a&b.exe").contains(r#"Executable="a&amp;b.exe""#));
    }
}
