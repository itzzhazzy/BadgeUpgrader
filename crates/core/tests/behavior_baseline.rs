//! Behaviour pins for the pure logic in `badgeupgrader-core`.
//! These assert observable results only, so they stay valid across refactors.

use badgeupgrader_core::account::{ANALYTICS_MAX_AGE_SEC, AccountRecord};
use badgeupgrader_core::discord::catalog::{CatalogGame, is_safe_binary_name, parse_catalog};
use badgeupgrader_core::discord::clock::now_sec;
use badgeupgrader_core::discord::identity::{ClientIdentity, cookie_from_paste, normalize_token};
use badgeupgrader_core::discord::ranks::{LIVE_RANKS, standing_for};
use badgeupgrader_core::discord::reporter::PlaytimeReporter;
use badgeupgrader_core::playtime::EndpointProgress;
use badgeupgrader_core::golive::parse_voice_channel_ref;

#[test]
fn token_cleaning_strips_quotes_and_prefixes() {
    assert_eq!(normalize_token("  \"abc.def\"  "), "abc.def");
    assert_eq!(normalize_token("'Bearer xyz'"), "xyz");
    assert_eq!(normalize_token("Bot  tok "), "tok");
    assert_eq!(normalize_token(""), "");
}

#[test]
fn cookie_extraction_handles_header_paste_and_bare_value() {
    assert_eq!(cookie_from_paste("cookie: a=1; b=2"), "a=1; b=2");
    assert_eq!(cookie_from_paste("GET /x\nCookie: \"a=1\"\nHost: y"), "a=1");
    assert_eq!(cookie_from_paste("  a=1; b=2 "), "a=1; b=2");
}

#[test]
fn binary_name_validation_rejects_unsafe_paths() {
    for ok in ["game.exe", "dir/game.exe", "Some Game/run.exe"] {
        assert!(is_safe_binary_name(ok), "{ok}");
    }
    for bad in ["", "../x.exe", "a//b.exe", "./a.exe", "con.exe", "NUL", "a/COM1.txt", "bad:name.exe", "trail.", "sp ", "a|b", "x\u{1}y"] {
        assert!(!is_safe_binary_name(bad), "{bad:?}");
    }
}

#[test]
fn catalog_parsing_filters_and_dedupes() {
    let raw = r#"[
      {"id":"100","name":"Alpha","executables":[{"os":"linux","name":"a"},{"os":"win32","name":"alpha.exe"}]},
      {"id":200,"name":"Beta","executables":[{"os":"win32","name":"dir/beta.exe"}]},
      {"id":"100","name":"Dup","executables":[{"os":"win32","name":"dup.exe"}]},
      {"id":"abc","name":"BadId","executables":[{"os":"win32","name":"x.exe"}]},
      {"id":"300","name":"NoWin","executables":[{"os":"linux","name":"x"}]},
      {"id":"400","executables":[{"os":"win32","name":"con.exe"},{"os":"win32","name":"ok.exe"}]},
      {"id":"500","name":"NoExe"},
      {"id":"","name":"Empty","executables":[{"os":"win32","name":"e.exe"}]}
    ]"#;
    let got = parse_catalog(raw).unwrap();
    let summary: Vec<_> = got.iter().map(|t| (t.id.as_str(), t.name.as_str(), t.exe.as_str())).collect();
    assert_eq!(
        summary,
        vec![
            ("100", "Alpha", "alpha.exe"),
            ("200", "Beta", "dir/beta.exe"),
            ("400", "Unknown Game", "ok.exe"),
        ]
    );
    assert!(parse_catalog("not json").is_err());
}

#[test]
fn stream_rank_lookup() {
    let none = standing_for(0.0);
    assert_eq!((none.level(), none.name(), none.upcoming), (0, "None", Some(LIVE_RANKS[0])));
    assert_eq!(standing_for(0.99).level(), 0);
    assert_eq!(standing_for(1.0).name(), "Newcomer");
    let mid = standing_for(74.9);
    assert_eq!((mid.level(), mid.name(), mid.upcoming), (3, "Breakout", Some(LIVE_RANKS[3])));
    let top = standing_for(5000.0);
    assert_eq!((top.level(), top.name(), top.upcoming), (10, "Phenomenon", None));
    assert_eq!(LIVE_RANKS.len(), 10);
}

#[test]
fn voice_channel_reference_parsing() {
    let id = "123456789012345678";
    assert_eq!(parse_voice_channel_ref(id), id);
    assert_eq!(parse_voice_channel_ref(&format!("https://discord.com/channels/1/{id}")), id);
    assert_eq!(parse_voice_channel_ref("12345"), "");
    assert_eq!(parse_voice_channel_ref("nope"), "");
}

fn title(id: &str) -> CatalogGame {
    CatalogGame { id: id.into(), name: format!("G{id}"), exe: format!("{id}.exe") }
}

#[test]
fn auto_progress_resume_and_budget() {
    let titles: Vec<_> = ["a", "b", "c", "d"].iter().map(|i| title(i)).collect();
    let mut p = EndpointProgress::default();
    assert_eq!(p.resume_index(&titles), 0);
    p.mark(1, &titles[1], 0.472);
    assert_eq!(p.index, 2);
    assert_eq!(p.resume_index(&titles), 2);
    // catalog shifted: last processed title moved, resume follows it
    let shifted: Vec<_> = ["x", "a", "b", "c", "d"].iter().map(|i| title(i)).collect();
    assert_eq!(p.resume_index(&shifted), 3);
    // index beyond catalog is clamped
    p.index = 99;
    p.last_id.clear();
    assert_eq!(p.resume_index(&titles), 4);
    // daily budget: 24h / 0.472h = 50 titles
    assert_eq!(EndpointProgress::default().titles_left_today(), 50);
    assert_eq!(p.titles_left_today(), 50 - 1);
}

#[test]
fn account_state_refresh_rules() {
    let mut s = AccountRecord::default();
    assert!(s.analytics_is_stale());
    s.analytics_token = "t".into();
    s.fetched_at = now_sec();
    assert!(!s.analytics_is_stale());
    s.fetched_at = now_sec() - ANALYTICS_MAX_AGE_SEC - 5;
    assert!(s.analytics_is_stale());
    assert_eq!((s.stream_mode, s.stream_break_min, s.theme.as_str()), (4, 60, "Purple"));
}

#[test]
fn telemetry_session_shape() {
    let f = PlaytimeReporter::default();
    let ctx = ClientIdentity {
        session_id: "hb".into(),
        launch_id: "sig".into(),
        properties_b64: String::new(),
        properties: serde_json::Value::Null,
    };
    let st = AccountRecord::default();
    let ev = f.session_events(&title("7"), 60_000, &st, &ctx);
    let kinds: Vec<_> = ev.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["running_game_heartbeat", "launch_game", "running_game_heartbeat"]);
    assert_eq!(ev[0]["properties"]["initial_heartbeat"], true);
    assert_eq!(ev[2]["properties"]["final_heartbeat"], true);
    assert_eq!(ev[2]["properties"]["duration_tracked_ms"], 60_000);
    let seqs: Vec<_> = ev.iter().map(|e| e["properties"]["event_sequence_number"].as_u64().unwrap()).collect();
    assert_eq!(seqs, [1, 2, 3]);
    assert_eq!(ev[1]["properties"]["game_id"], "7");
    assert!(ev[1]["properties"].get("executable_fingerprint").is_none());
}
