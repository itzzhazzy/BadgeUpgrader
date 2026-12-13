//! `session.json` written by earlier releases must load unchanged, survive a save,
//! and keep keys this version does not know about.

use badgeupgrader_core::account::{AccountRecord, session_path};
use serde_json::{Value, json};

#[test]
fn legacy_session_file_round_trips() {
    let dir = std::env::temp_dir().join(format!("badgeupgrader-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Single test in this binary, so mutating the environment is race-free.
    unsafe { std::env::set_var("BADGEUPGRADER_DIR", &dir) };

    let legacy = json!({
        "token": "tok.en.value",
        "cookie": "a=1; b=2",
        "analytics_token": "an",
        "watcher_token": "wt",
        "github_token": "gh",
        "github_user": "someone",
        "fetched_at": 1700000000u64,
        "used_games": ["1", "2"],
        "total_games_claimed": 7,
        "total_hours_claimed": 3.304,
        "stream_mode": 2,
        "theme": "Gold",
        "field_from_a_future_release": { "keep": true }
    });
    std::fs::write(session_path(), serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

    let mut acct = AccountRecord::load();
    assert_eq!(
        (acct.token.as_str(), acct.cookie.as_str(), acct.analytics_token.as_str()),
        ("tok.en.value", "a=1; b=2", "an")
    );
    assert_eq!((acct.watcher_token.as_str(), acct.github_token.as_str()), ("wt", "gh"));
    assert_eq!((acct.used_games.len(), acct.total_games_claimed, acct.stream_mode), (2, 7, 2));
    assert_eq!(acct.theme, "Gold");

    acct.total_games_claimed += 1;
    acct.save().unwrap();

    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(session_path()).unwrap()).unwrap();
    assert_eq!(on_disk["field_from_a_future_release"], json!({ "keep": true }), "unknown keys survive");
    assert_eq!(on_disk["total_games_claimed"], 8);
    assert!(on_disk.get("token").is_some() && on_disk.get("analytics_token").is_some(), "key names unchanged");
    assert!(!dir.join("session.json.tmp").exists(), "temp file renamed away");

    let again = AccountRecord::load();
    assert_eq!((again.token.as_str(), again.total_games_claimed), ("tok.en.value", 8));

    // A corrupt file is moved aside, not deleted, and defaults are returned.
    std::fs::write(session_path(), "{ not json").unwrap();
    let fresh = AccountRecord::load();
    assert!(fresh.token.is_empty());
    let moved = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with("session.json.broken-"));
    assert!(moved, "corrupt file preserved");

    let _ = std::fs::remove_dir_all(&dir);
}
