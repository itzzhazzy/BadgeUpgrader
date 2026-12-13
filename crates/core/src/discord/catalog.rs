//! The detectable-games catalog: the list of titles Discord can recognise as running.

use crate::account::data_dir;
use anyhow::Result;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

pub const DETECTABLES_URL: &str = "https://cdn.discordapp.com/detectables/games.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogGame {
    /// Discord's application id (digits only).
    pub id: String,
    pub name: String,
    /// Windows executable path as listed by Discord.
    pub exe: String,
}

pub fn cache_path() -> PathBuf {
    data_dir().join("data").join("games.json")
}

const RESERVED_DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1",
    "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn segment_is_safe(seg: &str) -> bool {
    let stem = seg.split('.').next().unwrap_or("").to_ascii_uppercase();
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && !seg.ends_with(['.', ' '])
        && !RESERVED_DEVICE_NAMES.contains(&stem.as_str())
        && !seg.chars().any(|c| (c as u32) < 32 || "<>:\"\\|?*".contains(c))
}

/// An executable name is only trusted if every `/`-separated part is a plain,
/// portable file name (no traversal, no reserved Windows device names).
pub fn is_safe_binary_name(name: &str) -> bool {
    !name.is_empty() && name.split('/').all(segment_is_safe)
}

/// Catalog ids may be strings or numbers; only all-digit ids are accepted.
fn digit_id(entry: &Value) -> Option<String> {
    let id = match entry.get("id")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

fn windows_exe(entry: &Value) -> Option<String> {
    entry
        .get("executables")?
        .as_array()?
        .iter()
        .filter(|exe| exe.get("os").and_then(Value::as_str) == Some("win32"))
        .filter_map(|exe| exe.get("name").and_then(Value::as_str))
        .find(|name| is_safe_binary_name(name))
        .map(str::to_string)
}

pub fn parse_catalog(raw_json: &str) -> Result<Vec<CatalogGame>> {
    let entries: Vec<Value> = serde_json::from_str(raw_json)?;
    let mut seen = HashSet::new();
    let games = entries
        .iter()
        .filter_map(|entry| Some((entry, digit_id(entry)?)))
        // An id counts as seen even if the entry is later dropped for lacking a usable exe.
        .filter(|(_, id)| seen.insert(id.clone()))
        .filter_map(|(entry, id)| {
            Some(CatalogGame {
                id,
                name: entry.get("name").and_then(Value::as_str).unwrap_or("Unknown Game").to_string(),
                exe: windows_exe(entry)?,
            })
        })
        .collect();
    Ok(games)
}

/// Returns the cached catalog when it is usable, otherwise downloads and caches a fresh copy.
pub async fn load(http: &reqwest::Client) -> Result<Vec<CatalogGame>> {
    let cache = cache_path();
    if let Some(games) = std::fs::read_to_string(&cache)
        .ok()
        .and_then(|raw| parse_catalog(&raw).ok())
        .filter(|games| !games.is_empty())
    {
        return Ok(games);
    }
    let raw = http
        .get(DETECTABLES_URL)
        .header("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(30))
        .send()
        .await?
        .text()
        .await?;
    if let Some(dir) = cache.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&cache, &raw);
    parse_catalog(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_registered_even_when_exe_missing() {
        let raw = r#"[
          {"id":"1","name":"NoExe","executables":[{"os":"linux","name":"x"}]},
          {"id":"1","name":"Later","executables":[{"os":"win32","name":"later.exe"}]},
          {"id":"2","name":"Fine","executables":[{"os":"win32","name":"fine.exe"}]}
        ]"#;
        let games = parse_catalog(raw).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0], CatalogGame { id: "2".into(), name: "Fine".into(), exe: "fine.exe".into() });
    }

    #[test]
    fn first_safe_windows_exe_wins() {
        let raw = r#"[{"id":"9","executables":[
            {"os":"win32","name":"../evil.exe"},{"os":"darwin","name":"mac"},{"os":"win32","name":"good.exe"}]}]"#;
        let games = parse_catalog(raw).unwrap();
        assert_eq!((games[0].exe.as_str(), games[0].name.as_str()), ("good.exe", "Unknown Game"));
    }

    #[test]
    fn non_object_entries_are_ignored() {
        let games = parse_catalog(r#"[1,"x",null,{"id":3.5},{"id":"4","executables":"nope"}]"#).unwrap();
        assert!(games.is_empty());
    }
}
