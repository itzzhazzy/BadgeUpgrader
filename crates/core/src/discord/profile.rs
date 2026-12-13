//! Account lookups: who the token belongs to, which badges are showing,
//! and the short-lived analytics token needed for playtime reports.

use super::clock::now_sec;
use super::identity::USER_AGENT;
use crate::account::AccountRecord;
use anyhow::{Context, Result, anyhow};
use serde_json::Value;
use std::time::Duration;

pub const ME_WITH_ANALYTICS_URL: &str = "https://discord.com/api/v9/users/@me?with_analytics_token=true";
pub const USERS_API: &str = "https://discord.com/api/v9/users";

#[derive(Debug, Clone)]
pub struct UserProfile {
    pub id: String,
    pub username: String,
    pub global_name: String,
    pub discriminator: String,
}

#[derive(Debug, Clone)]
pub struct BadgeInfo {
    pub id: String,
    pub description: String,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

impl UserProfile {
    pub fn from_json(v: &Value) -> Self {
        Self {
            id: text(v, "id").unwrap_or_default(),
            username: text(v, "username").unwrap_or_default(),
            global_name: text(v, "global_name").unwrap_or_default(),
            discriminator: text(v, "discriminator").unwrap_or_else(|| "0".into()),
        }
    }
}

fn badges_from_profile(v: &Value) -> Vec<BadgeInfo> {
    v.get("badges")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let id = text(b, "id").filter(|id| !id.is_empty())?;
            let description = text(b, "description").unwrap_or_else(|| id.clone());
            Some(BadgeInfo { id, description })
        })
        .collect()
}

fn authed_get(http: &reqwest::Client, url: &str, token: &str, props_b64: &str) -> reqwest::RequestBuilder {
    http.get(url)
        .header("authorization", token)
        .header("user-agent", USER_AGENT)
        .header("x-super-properties", props_b64)
        .timeout(Duration::from_secs(15))
}

/// Fetches the analytics token that Discord hands out alongside the account record.
pub async fn fetch_analytics_token(http: &reqwest::Client, token: &str, props_b64: &str) -> Result<(String, UserProfile)> {
    let resp = authed_get(http, ME_WITH_ANALYTICS_URL, token, props_b64)
        .send()
        .await
        .context("Failed to reach Discord @me")?;
    let status = resp.status();
    if status.as_u16() == 401 {
        return Err(anyhow!("Discord rejected the account token (HTTP 401)"));
    }
    if !status.is_success() {
        return Err(anyhow!("Authentication rejected by endpoint (HTTP {})", status.as_u16()));
    }
    let body: Value = resp.json().await?;
    let analytics = text(&body, "analytics_token").ok_or_else(|| anyhow!("Upstream response omitted analytics_token"))?;
    Ok((analytics, UserProfile::from_json(&body)))
}

/// Refreshes the stored analytics token when it is missing or stale.
/// Returns the profile only when a refresh actually happened.
pub async fn ensure_analytics_token(
    http: &reqwest::Client,
    account: &mut AccountRecord,
    props_b64: &str,
) -> Result<Option<UserProfile>> {
    if !account.analytics_is_stale() {
        return Ok(None);
    }
    let (analytics, profile) = fetch_analytics_token(http, &account.token, props_b64).await?;
    account.analytics_token = analytics;
    account.fetched_at = now_sec();
    account.save()?;
    Ok(Some(profile))
}

pub async fn fetch_profile_and_badges(
    http: &reqwest::Client,
    token: &str,
    props_b64: &str,
) -> Result<(UserProfile, Vec<BadgeInfo>)> {
    let resp = authed_get(http, &format!("{USERS_API}/@me"), token, props_b64).send().await?;
    if !resp.status().is_success() {
        return Err(anyhow!("HTTP {} fetching @me", resp.status().as_u16()));
    }
    let profile = UserProfile::from_json(&resp.json::<Value>().await?);
    if profile.id.is_empty() {
        return Ok((profile, Vec::new()));
    }
    // A failed badge lookup is not fatal: the identity is still useful on its own.
    let badges = match authed_get(http, &format!("{USERS_API}/{}/profile", profile.id), token, props_b64).send().await {
        Ok(r) => r.json::<Value>().await.map(|v| badges_from_profile(&v)).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    Ok((profile, badges))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn profile_defaults() {
        let p = UserProfile::from_json(&json!({"id": "5", "username": "u"}));
        assert_eq!((p.id.as_str(), p.global_name.as_str(), p.discriminator.as_str()), ("5", "", "0"));
    }

    #[test]
    fn badge_parsing_skips_blank_ids_and_defaults_description() {
        let v = json!({"badges": [
            {"id": "hypesquad_house_1", "description": "HypeSquad Bravery"},
            {"id": "early_supporter"},
            {"id": "", "description": "blank"},
            {"description": "no id"}
        ]});
        let b = badges_from_profile(&v);
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].description, "early_supporter");
        assert!(badges_from_profile(&json!({})).is_empty());
    }
}
