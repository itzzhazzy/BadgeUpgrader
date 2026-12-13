//! Builds and submits game-activity reports in the shape Discord's own client uses.
//!
//! One [`GameSession`] is three events (opening heartbeat, launch, closing
//! heartbeat). Sessions are grouped into requests of [`TITLES_PER_REQUEST`].

use super::catalog::CatalogGame;
use super::clock::now_ms;
use super::identity::{ClientIdentity, LOCALE, TIMEZONE, USER_AGENT};
use crate::account::AccountRecord;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use uuid::Uuid;

pub const ANALYTICS_ENDPOINT: &str = "https://discord.com/api/v9/science";
pub const TITLES_PER_REQUEST: usize = 50;
pub const BATCH_PAUSE_MS: u64 = 300;

const MAX_ATTEMPTS: u32 = 3;
const ACCEPTED: u16 = 204;

/// What to do after a response with `status`, given the 1-based `attempt` number.
/// `None` means the response is final.
pub fn retry_delay(status: u16, retry_after: Option<&str>, attempt: u32) -> Option<Duration> {
    match status {
        429 => {
            let secs = retry_after
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|s| s.is_finite())
                .unwrap_or(5.0);
            Some(Duration::from_secs_f64(secs.clamp(1.0, 60.0)))
        }
        500.. => Some(backoff(attempt)),
        _ => None,
    }
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(2 * u64::from(attempt))
}

/// Result of [`PlaytimeReporter::submit_games`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOutcome {
    /// Number of games Discord accepted before stopping.
    pub accepted: usize,
    /// `(1-based batch number, HTTP status or 0 for network failure)` of the request that ended the run.
    pub stopped_at: Option<(usize, u16)>,
}

/// Handed to the per-batch callback after Discord accepts a request.
pub struct AcceptedBatch<'a> {
    pub number: usize,
    /// Index into the submitted slice of the first game in this batch.
    pub offset: usize,
    pub games: &'a [CatalogGame],
    /// Cumulative accepted games, this batch included.
    pub accepted_total: usize,
}

pub struct PlaytimeReporter {
    endpoint: String,
    sequence: AtomicU64,
    pause: Duration,
}

impl Default for PlaytimeReporter {
    fn default() -> Self {
        Self::with_endpoint(ANALYTICS_ENDPOINT, Duration::from_millis(BATCH_PAUSE_MS))
    }
}

impl PlaytimeReporter {
    pub fn with_endpoint(endpoint: impl Into<String>, pause: Duration) -> Self {
        Self { endpoint: endpoint.into(), sequence: AtomicU64::new(0), pause }
    }

    fn next_seq(&self) -> u64 {
        self.sequence.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn launch_event(&self, game: &CatalogGame, account: &AccountRecord, id: &ClientIdentity) -> Value {
        let ts = now_ms();
        let mut props = json!({
            "client_track_timestamp": ts,
            "client_heartbeat_session_id": id.session_id,
            "event_sequence_number": self.next_seq(),
            "game": game.name,
            "game_id": game.id,
            "verified": true,
            "elevated": false,
            "is_launcher": false,
            "game_platform": "desktop",
            "detection_method": "verified_game",
            "is_overlay_enabled": false,
            "is_overlay_game_enabled": true,
            "is_overlay_game_source": "OOP_DEFAULT_DATABASE",
            "fullscreen_type": "UNKNOWN",
            "hardware_display_count": 1,
            "overlay_method": "Disabled",
            "activity_status_enabled": true,
            "activity_status_shared_guilds": [],
            "current_user_status": "online",
            "game_detection_enabled": true,
            "executable_path": game.exe,
            "voice_channel_id": Value::Null,
            "voice_channel_type": Value::Null,
            "voice_channel_bitrate": Value::Null,
            "voice_channel_guild_id": Value::Null,
            "hidden_by_distributor": false,
            "game_metadata": Value::Null,
            "client_performance_cpu": Value::Null,
            "client_performance_memory": Value::Null,
            "cpu_core_count": Value::Null,
            "accessibility_features": 0,
            "rendered_locale": LOCALE,
            "launch_signature": id.launch_id,
            "client_rtc_state": Value::Null,
            "client_app_state": "focused",
            "client_send_timestamp": ts
        });
        if !account.fingerprint.is_empty() {
            props["executable_fingerprint"] = account.fingerprint.clone().into();
        }
        json!({ "type": "launch_game", "properties": props })
    }

    fn heartbeat_event(&self, game: &CatalogGame, beat: Heartbeat<'_>, id: &ClientIdentity) -> Value {
        json!({
            "type": "running_game_heartbeat",
            "properties": {
                "client_track_timestamp": beat.at_ms,
                "client_heartbeat_session_id": id.session_id,
                "event_sequence_number": self.next_seq(),
                "game_id": game.id,
                "game_name": game.name,
                "game_metadata": Value::Null,
                "game_executable": game.exe,
                "game_detection_enabled": true,
                "initial_heartbeat": beat.initial,
                "final_heartbeat": beat.last,
                "game_session_id": beat.game_session,
                "duration_tracked_ms": beat.duration_ms,
                "rtc_connection_id": Value::Null,
                "media_session_id": Value::Null,
                "launch_signature": id.launch_id,
                "client_app_state": "focused",
                "client_send_timestamp": beat.at_ms
            }
        })
    }

    /// The three events that make up one play session of `duration_ms`.
    pub fn session_events(
        &self,
        game: &CatalogGame,
        duration_ms: u64,
        account: &AccountRecord,
        id: &ClientIdentity,
    ) -> Vec<Value> {
        let game_session = Uuid::new_v4().to_string();
        let end = now_ms();
        let start = end.saturating_sub(duration_ms);
        let opening = Heartbeat { game_session: &game_session, duration_ms: 0, initial: true, last: false, at_ms: start };
        let closing = Heartbeat { game_session: &game_session, duration_ms, initial: false, last: true, at_ms: end };
        vec![
            self.heartbeat_event(game, opening, id),
            self.launch_event(game, account, id),
            self.heartbeat_event(game, closing, id),
        ]
    }

    /// Sends one request and returns the final HTTP status (0 if the network failed every time).
    pub async fn submit_events(
        &self,
        http: &reqwest::Client,
        events: &[Value],
        account: &AccountRecord,
        id: &ClientIdentity,
    ) -> u16 {
        let envelope = json!({ "token": account.analytics_token, "events": events });
        for attempt in 1..=MAX_ATTEMPTS {
            let final_attempt = attempt == MAX_ATTEMPTS;
            let request = http
                .post(&self.endpoint)
                .header("accept", "*/*")
                .header("accept-language", LOCALE)
                .header("authorization", &account.token)
                .header("content-type", "application/json")
                .header("cookie", &account.cookie)
                .header("origin", "https://discord.com")
                .header("referer", "https://discord.com/channels/@me")
                .header("user-agent", USER_AGENT)
                .header("x-debug-options", "bugReporterEnabled")
                .header("x-discord-locale", LOCALE)
                .header("x-discord-timezone", TIMEZONE)
                .header("x-super-properties", &id.properties_b64)
                .json(&envelope)
                .timeout(Duration::from_secs(15));

            let wait = match request.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let header = resp.headers().get("retry-after").and_then(|v| v.to_str().ok());
                    match retry_delay(status, header, attempt) {
                        Some(delay) if !final_attempt => delay,
                        _ => return status,
                    }
                }
                Err(_) if !final_attempt => backoff(attempt),
                Err(_) => return 0,
            };
            tokio::time::sleep(wait).await;
        }
        0
    }

    /// Reports `games` in requests of [`TITLES_PER_REQUEST`], stopping at the first
    /// rejected request. `after_accept` runs once per accepted request so callers can
    /// record progress and report it however they like.
    pub async fn submit_games<F>(
        &self,
        http: &reqwest::Client,
        account: &mut AccountRecord,
        id: &ClientIdentity,
        games: &[CatalogGame],
        duration_ms: u64,
        mut after_accept: F,
    ) -> BatchOutcome
    where
        F: FnMut(&mut AccountRecord, AcceptedBatch<'_>),
    {
        let mut accepted = 0usize;
        for (index, chunk) in games.chunks(TITLES_PER_REQUEST).enumerate() {
            let events: Vec<Value> = chunk
                .iter()
                .flat_map(|game| self.session_events(game, duration_ms, account, id))
                .collect();
            let status = self.submit_events(http, &events, account, id).await;
            if status != ACCEPTED {
                return BatchOutcome { accepted, stopped_at: Some((index + 1, status)) };
            }
            let offset = accepted;
            accepted += chunk.len();
            after_accept(account, AcceptedBatch { number: index + 1, offset, games: chunk, accepted_total: accepted });
            tokio::time::sleep(self.pause).await;
        }
        BatchOutcome { accepted, stopped_at: None }
    }
}

struct Heartbeat<'a> {
    game_session: &'a str,
    duration_ms: u64,
    initial: bool,
    last: bool,
    at_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_policy() {
        assert_eq!(retry_delay(204, None, 1), None);
        assert_eq!(retry_delay(403, None, 1), None);
        assert_eq!(retry_delay(429, None, 1), Some(Duration::from_secs(5)));
        assert_eq!(retry_delay(429, Some("0.2"), 1), Some(Duration::from_secs(1)));
        assert_eq!(retry_delay(429, Some("900"), 1), Some(Duration::from_secs(60)));
        assert_eq!(retry_delay(429, Some("junk"), 2), Some(Duration::from_secs(5)));
        assert_eq!(retry_delay(429, Some("NaN"), 2), Some(Duration::from_secs(5)));
        assert_eq!(retry_delay(502, None, 1), Some(Duration::from_secs(2)));
        assert_eq!(retry_delay(500, None, 2), Some(Duration::from_secs(4)));
    }
}
