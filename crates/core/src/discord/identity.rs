//! The client identity presented to Discord: user agent, build metadata,
//! the base64 properties header and helpers for credentials pasted by the user.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

pub const PROPERTIES_MIRROR_URL: &str = "https://cordapi.dolfi.es/api/v2/properties/windows";
pub const APP_URL: &str = "https://discord.com/app";

pub const CLIENT_VERSION: &str = "1.0.9228";
pub const CLIENT_BUILD: u64 = 594031;
pub const NATIVE_BUILD: u64 = 79580;
pub const OS_VERSION: &str = "10.0.26200";
pub const LOCALE: &str = "en-US";
pub const TIMEZONE: &str = "UTC";
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) discord/1.0.9228 Chrome/138.0.7204.251 Electron/37.6.0 Safari/537.36";

/// Per-process identity: two random ids plus the properties blob sent as
/// `x-super-properties` on every request.
#[derive(Debug, Clone)]
pub struct ClientIdentity {
    pub session_id: String,
    pub launch_id: String,
    pub properties_b64: String,
    pub properties: Value,
}

impl ClientIdentity {
    pub async fn establish(http: &reqwest::Client) -> Self {
        let session_id = Uuid::new_v4().to_string();
        let launch_id = Uuid::new_v4().to_string();
        let (properties_b64, properties) = build_properties(http, &launch_id, &session_id).await;
        Self { session_id, launch_id, properties_b64, properties }
    }
}

/// Offline defaults used when the live properties mirror is unreachable.
pub fn builtin_properties() -> Value {
    json!({
        "os": "Windows",
        "browser": "Discord Client",
        "release_channel": "stable",
        "client_version": CLIENT_VERSION,
        "os_version": OS_VERSION,
        "os_arch": "x64",
        "app_arch": "x64",
        "system_locale": LOCALE,
        "has_client_mods": false,
        "browser_user_agent": USER_AGENT,
        "browser_version": "42.7.1",
        "os_sdk_version": "26200",
        "client_build_number": CLIENT_BUILD,
        "native_build_number": NATIVE_BUILD,
        "client_event_source": Value::Null,
        "client_app_state": "focused"
    })
}

async fn mirrored_properties(http: &reqwest::Client) -> Option<Value> {
    let resp = http
        .post(PROPERTIES_MIRROR_URL)
        .header("content-type", "application/json")
        .header("user-agent", USER_AGENT)
        .body("{}")
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .ok()?;
    let mut body: Value = resp.json().await.ok()?;
    let props = body.get_mut("properties")?.take();
    props.is_object().then_some(props)
}

/// Returns `(base64, json)` for the properties header, stamped with this run's ids.
pub async fn build_properties(http: &reqwest::Client, launch_id: &str, session_id: &str) -> (String, Value) {
    let mut props = mirrored_properties(http).await.unwrap_or_else(builtin_properties);
    stamp_ids(&mut props, launch_id, session_id);
    let encoded = STANDARD.encode(props.to_string());
    (encoded, props)
}

fn stamp_ids(props: &mut Value, launch_id: &str, session_id: &str) {
    if let Some(map) = props.as_object_mut() {
        map.insert("client_launch_id".into(), Uuid::new_v4().to_string().into());
        map.insert("launch_signature".into(), launch_id.into());
        map.insert("client_heartbeat_session_id".into(), session_id.into());
    }
}

/// Collects the `name=value` pairs Discord's landing page asks a browser to store.
pub async fn bootstrap_cookies(http: &reqwest::Client) -> String {
    let Ok(resp) = http
        .get(APP_URL)
        .header("user-agent", USER_AGENT)
        .timeout(Duration::from_secs(15))
        .send()
        .await
    else {
        return String::new();
    };
    resp.headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|line| line.split(';').next())
        .filter(|pair| pair.contains('='))
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("; ")
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches('"').trim_matches('\'')
}

/// Accepts a raw token as pasted by a person: surrounding quotes, whitespace
/// and `Bearer `/`Bot ` prefixes are removed.
pub fn normalize_token(raw: &str) -> String {
    let mut token = unquote(raw);
    for prefix in ["Bearer ", "Bot "] {
        if let Some(rest) = token.strip_prefix(prefix) {
            token = rest.trim();
        }
    }
    token.to_string()
}

/// Accepts either a bare cookie string or a pasted `Cookie:` request header
/// (possibly among other header lines) and returns just the cookie value.
pub fn cookie_from_paste(raw: &str) -> String {
    const LABEL: &str = "cookie:";
    raw.lines()
        .find_map(|line| {
            let at = line.to_ascii_lowercase().find(LABEL)?;
            Some(unquote(&line[at + LABEL.len()..]).to_string())
        })
        .unwrap_or_else(|| raw.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_prefixes_and_quotes() {
        assert_eq!(normalize_token("  \"abc.def\"  "), "abc.def");
        assert_eq!(normalize_token("'Bearer xyz'"), "xyz");
        assert_eq!(normalize_token("Bot  tok "), "tok");
        assert_eq!(normalize_token(""), "");
    }

    #[test]
    fn cookie_paste_variants() {
        assert_eq!(cookie_from_paste("cookie: a=1; b=2"), "a=1; b=2");
        assert_eq!(cookie_from_paste("GET /x\nCookie: \"a=1\"\nHost: y"), "a=1");
        assert_eq!(cookie_from_paste("  a=1; b=2 "), "a=1; b=2");
    }

    #[test]
    fn builtin_properties_carry_build_numbers() {
        let p = builtin_properties();
        assert_eq!(p["client_build_number"], CLIENT_BUILD);
        assert_eq!(p["client_version"], CLIENT_VERSION);
    }

    #[test]
    fn stamping_adds_the_three_ids() {
        let mut p = builtin_properties();
        stamp_ids(&mut p, "launch", "session");
        assert_eq!(p["launch_signature"], "launch");
        assert_eq!(p["client_heartbeat_session_id"], "session");
        assert!(p["client_launch_id"].as_str().is_some_and(|s| s.len() == 36));
    }
}
