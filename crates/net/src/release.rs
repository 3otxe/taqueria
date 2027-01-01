//! What a GitHub release says, for the updaters of both systems.

use serde_json::Value;

const LATEST: &str = "https://api.github.com/repos/3otxe/taqueria/releases/latest";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    /// What changed: the release notes' lines, without the build footer.
    pub notes: Vec<String>,
}

/// The release's version and its `name` download. `None` without that file or a published digest
/// (nothing unverifiable gets run).
pub fn parse(v: &Value, name: &str) -> Option<Release> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == name)?;
    let url = asset["browser_download_url"].as_str()?.to_owned();
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    Some(Release { version, url, sha256, notes: notes(v["body"].as_str().unwrap_or("")) })
}

/// The notes' own lines: the Actions footer (build log, sha256, verify command) is for GitHub only.
pub fn notes(body: &str) -> Vec<String> {
    body.lines()
        .take_while(|l| !l.starts_with("built by github actions"))
        .map(|l| l.trim().trim_start_matches(['-', '*']).trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect()
}

/// `remote` is a later version than `local` ("0.1.10" > "0.1.9"). A beta comes before its final
/// version: 0.4.0-beta.1 < 0.4.0-beta.2 < 0.4.0.
pub fn newer(remote: &str, local: &str) -> bool {
    let number = |p: &str| p.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u64>().unwrap_or(0);
    let key = |s: &str| {
        let (core, beta) = s.split_once('-').map_or((s, None), |(c, b)| (c, Some(b)));
        (core.split('.').map(number).collect::<Vec<_>>(), beta.is_none(), beta.map_or(0, number))
    };
    key(remote) > key(local)
}

/// A release newer than this build that has `name`, if there is one. Blocking; call from a worker.
pub fn check(name: &str) -> Result<Option<Release>, String> {
    let body = crate::cdn::get_github(LATEST, 1024 * 1024)?;
    let v: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    Ok(parse(&v, name).filter(|r| newer(&r.version, env!("CARGO_PKG_VERSION"))))
}
