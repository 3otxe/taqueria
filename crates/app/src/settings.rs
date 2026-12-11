//! Lumen's own small settings (zoom), in `%LOCALAPPDATA%\Lumen\settings.json`.

use std::path::PathBuf;

fn path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Lumen").join("settings.json")
}

fn read() -> serde_json::Value {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| serde_json::json!({}))
}

/// The zoom you left Lumen at.
pub fn zoom() -> Option<f32> {
    read()["zoom"].as_f64().map(|z| z as f32)
}

pub fn save_zoom(z: f32) {
    let mut v = read();
    v["zoom"] = (z as f64).into();
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, v.to_string());
}

/// Video volume and mute you left on, shared by the feed, reels and chats.
pub fn sound() -> (f32, bool) {
    let v = read();
    (v["volume"].as_f64().map_or(1.0, |x| x as f32), v["muted"].as_bool().unwrap_or(false))
}

pub fn save_sound(volume: f32, muted: bool) {
    let mut v = read();
    v["volume"] = (volume as f64).into();
    v["muted"] = muted.into();
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, v.to_string());
}

/// Closing the window keeps Lumen running in the tray (default on).
pub fn tray() -> bool {
    read()["tray"].as_bool().unwrap_or(true)
}

/// Lumen starts (hidden in the tray) when you sign in to Windows.
pub fn start_with_windows() -> bool {
    read()["start_with_windows"].as_bool().unwrap_or(false)
}

pub fn set(key: &str, on: bool) {
    let mut v = read();
    v[key] = on.into();
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, v.to_string());
}

/// The account this Lumen runs as (`--account <id>`; "main" by default).
pub fn account() -> String {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--account").and_then(|i| args.get(i + 1)).filter(|id| id.bytes().all(|b| b.is_ascii_alphanumeric())).cloned().unwrap_or_else(|| "main".into())
}

/// Each account signs in with its own WebView2 profile, so sessions never mix.
pub fn profile_dir(base: std::path::PathBuf, id: &str) -> std::path::PathBuf {
    if id == "main" { base } else { base.with_file_name(format!("WebView2-{id}")) }
}

/// Accounts you've signed in to here: (id, username).
pub fn accounts() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = read()["accounts"].as_array().into_iter().flatten().filter_map(|a| Some((a["id"].as_str()?.to_owned(), a["username"].as_str().unwrap_or("").to_owned()))).collect();
    if !list.iter().any(|(id, _)| id == "main") {
        list.insert(0, ("main".into(), String::new()));
    }
    list
}

/// Remember which username an account id is signed in as.
pub fn remember_account(id: &str, username: &str) {
    let mut list = accounts();
    match list.iter_mut().find(|(i, _)| i == id) {
        Some(a) if a.1 == username => return,
        Some(a) => a.1 = username.to_owned(),
        None => list.push((id.to_owned(), username.to_owned())),
    }
    let mut v = read();
    v["accounts"] = list.iter().map(|(id, u)| serde_json::json!({ "id": id, "username": u })).collect::<Vec<_>>().into();
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, v.to_string());
}

/// Restart Lumen signed in as account `id` (a new id: Instagram's sign-in opens for it).
pub fn switch_to(id: &str) -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?).args(["--live", "--account", id]).spawn().map(drop)
}
