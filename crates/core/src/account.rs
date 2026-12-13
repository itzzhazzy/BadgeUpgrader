//! The saved account: credentials, counters and preferences, persisted to `session.json`.
//!
//! Secret fields are encrypted at rest through [`secret_store`]; the on-disk
//! key names are part of the file format and must not change.

use crate::discord::clock::now_sec;
use crate::secret_store;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::PathBuf;

pub const ANALYTICS_MAX_AGE_SEC: u64 = 12 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountRecord {
    pub token: String,
    pub cookie: String,
    pub fingerprint: String,
    pub analytics_token: String,
    pub watcher_token: String,
    pub github_user: String,
    pub github_token: String,
    pub fetched_at: u64,
    pub used_games: Vec<String>,
    pub total_games_claimed: u64,
    pub total_hours_claimed: f64,
    pub total_stream_hours_claimed: f64,
    pub total_stream_sessions: u64,
    pub last_guild_id: String,
    pub last_channel_id: String,
    pub stream_mode: u8,
    pub stream_break_min: u32,
    pub stream_own_hours: f64,
    pub stream_own_break_min: u32,
    pub stream_channel_id: String,
    pub stream_channel_name: String,
    pub stream_debug: bool,
    pub theme: String,
    /// Secret fields that exist on disk but could not be decrypted this run.
    /// They are carried over untouched on save instead of being overwritten with blanks.
    #[serde(skip)]
    undecryptable: HashSet<&'static str>,
}

impl Default for AccountRecord {
    fn default() -> Self {
        Self {
            token: String::new(),
            cookie: String::new(),
            fingerprint: String::new(),
            analytics_token: String::new(),
            watcher_token: String::new(),
            github_user: String::new(),
            github_token: String::new(),
            fetched_at: 0,
            used_games: Vec::new(),
            total_games_claimed: 0,
            total_hours_claimed: 0.0,
            total_stream_hours_claimed: 0.0,
            total_stream_sessions: 0,
            last_guild_id: String::new(),
            last_channel_id: String::new(),
            stream_mode: 4,
            stream_break_min: 60,
            stream_own_hours: 2.0,
            stream_own_break_min: 20,
            stream_channel_id: String::new(),
            stream_channel_name: String::new(),
            stream_debug: false,
            theme: "Purple".to_string(),
            undecryptable: HashSet::new(),
        }
    }
}

type SecretSlot = fn(&mut AccountRecord) -> &mut String;

/// Every field that is stored encrypted, paired with its JSON key and accessor.
const SECRET_SLOTS: [(&str, SecretSlot); 5] = [
    ("token", |a| &mut a.token),
    ("cookie", |a| &mut a.cookie),
    ("analytics_token", |a| &mut a.analytics_token),
    ("watcher_token", |a| &mut a.watcher_token),
    ("github_token", |a| &mut a.github_token),
];

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("BADGEUPGRADER_DIR") {
        return PathBuf::from(dir);
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn session_path() -> PathBuf {
    data_dir().join("session.json")
}

fn read_json_object(path: &std::path::Path) -> Option<Map<String, Value>> {
    let raw = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

impl AccountRecord {
    /// Loads the saved account, or a fresh default if nothing usable is on disk.
    /// A corrupt file is moved aside (`session.json.broken-<unix time>`) rather than deleted.
    pub fn load() -> Self {
        let path = session_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(mut account) = serde_json::from_str::<Self>(raw.trim_start_matches('\u{feff}')) else {
            let _ = std::fs::rename(&path, path.with_file_name(format!("session.json.broken-{}", now_sec())));
            return Self::default();
        };

        let mut needs_encrypting = false;
        for (key, slot) in SECRET_SLOTS {
            let stored = std::mem::take(slot(&mut account));
            needs_encrypting |= !stored.is_empty() && !secret_store::is_protected(&stored) && secret_store::available();
            let plain = secret_store::reveal(key, &stored);
            if plain.is_empty() && secret_store::is_protected(&stored) {
                account.undecryptable.insert(key);
            }
            *slot(&mut account) = plain;
        }
        if needs_encrypting {
            let _ = account.save();
        }
        account
    }

    /// Writes the account to disk atomically (temp file + rename), encrypting secrets and
    /// preserving any unrelated keys already present in the file.
    pub fn save(&mut self) -> Result<()> {
        let path = session_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let on_disk = read_json_object(&path).unwrap_or_default();
        let mut merged = on_disk.clone();

        if let Value::Object(fields) = serde_json::to_value(&*self)? {
            merged.extend(fields);
        }

        for (key, slot) in SECRET_SLOTS {
            let plain = slot(self).clone();
            if plain.is_empty() && self.undecryptable.contains(key) {
                if let Some(previous) = on_disk.get(key) {
                    merged.insert(key.to_string(), previous.clone());
                    continue;
                }
            } else {
                self.undecryptable.remove(key);
            }
            merged.insert(key.to_string(), Value::String(secret_store::protect(key, &plain)));
        }

        let tmp = path.with_file_name("session.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(merged))?)?;
        let _ = secret_store::restrict_file(&tmp, true);
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn analytics_is_stale(&self) -> bool {
        self.analytics_token.is_empty() || now_sec().saturating_sub(self.fetched_at) > ANALYTICS_MAX_AGE_SEC
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_documented_values() {
        let a = AccountRecord::default();
        assert_eq!((a.stream_mode, a.stream_break_min, a.theme.as_str()), (4, 60, "Purple"));
        assert!(a.analytics_is_stale());
    }

    #[test]
    fn staleness_window() {
        let mut a = AccountRecord { analytics_token: "t".into(), fetched_at: now_sec(), ..Default::default() };
        assert!(!a.analytics_is_stale());
        a.fetched_at = now_sec() - ANALYTICS_MAX_AGE_SEC - 5;
        assert!(a.analytics_is_stale());
    }

    #[test]
    fn unknown_json_keys_deserialize_with_defaults() {
        let a: AccountRecord = serde_json::from_str(r#"{"theme":"Cyan","something_new":1}"#).unwrap();
        assert_eq!((a.theme.as_str(), a.stream_mode), ("Cyan", 4));
    }
}
