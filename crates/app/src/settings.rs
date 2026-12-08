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
