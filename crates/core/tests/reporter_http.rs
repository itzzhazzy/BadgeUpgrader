//! Exercises `PlaytimeReporter` over real HTTP against a throwaway local server.

use badgeupgrader_core::account::AccountRecord;
use badgeupgrader_core::discord::catalog::CatalogGame;
use badgeupgrader_core::discord::identity::ClientIdentity;
use badgeupgrader_core::discord::reporter::{BatchOutcome, PlaytimeReporter};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct MockServer {
    url: String,
    bodies: Arc<Mutex<Vec<Value>>>,
}

/// Replies to successive requests with the scripted `(status, extra header)` pairs, then 204 forever.
async fn mock(script: Vec<(u16, Option<&'static str>)>) -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/science", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let (seen, script) = (bodies.clone(), Arc::new(Mutex::new(VecDeque::from(script))));
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let (seen, script) = (seen.clone(), script.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                let (head_end, len) = loop {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (pos + 4, len);
                    }
                };
                while buf.len() < head_end + len {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                seen.lock().unwrap().push(serde_json::from_slice(&buf[head_end..head_end + len]).unwrap());
                let (status, extra) = script.lock().unwrap().pop_front().unwrap_or((204, None));
                let extra = extra.map(|h| format!("{h}\r\n")).unwrap_or_default();
                let reply = format!("HTTP/1.1 {status} X\r\n{extra}content-length: 0\r\nconnection: close\r\n\r\n");
                sock.write_all(reply.as_bytes()).await.unwrap();
            });
        }
    });
    MockServer { url, bodies }
}

fn games(n: usize) -> Vec<CatalogGame> {
    (0..n).map(|i| CatalogGame { id: i.to_string(), name: format!("G{i}"), exe: format!("g{i}.exe") }).collect()
}

fn identity() -> ClientIdentity {
    ClientIdentity { session_id: "s".into(), launch_id: "l".into(), properties_b64: "e30=".into(), properties: Value::Null }
}

fn account() -> AccountRecord {
    let mut a = AccountRecord::default();
    a.token = "tok".into();
    a.analytics_token = "an".into();
    a
}

#[tokio::test]
async fn splits_into_requests_of_fifty_and_reports_each_batch() {
    let server = mock(vec![]).await;
    let reporter = PlaytimeReporter::with_endpoint(&server.url, Duration::ZERO);
    let (http, mut acct) = (reqwest::Client::new(), account());
    let list = games(120);
    let mut seen = Vec::new();

    let out = reporter
        .submit_games(&http, &mut acct, &identity(), &list, 1000, |_, b| {
            seen.push((b.number, b.offset, b.games.len(), b.accepted_total));
        })
        .await;

    assert_eq!(out, BatchOutcome { accepted: 120, stopped_at: None });
    assert_eq!(seen, vec![(1, 0, 50, 50), (2, 50, 50, 100), (3, 100, 20, 120)]);
    let bodies = server.bodies.lock().unwrap();
    let sizes: Vec<_> = bodies.iter().map(|b| b["events"].as_array().unwrap().len()).collect();
    assert_eq!(sizes, [150, 150, 60]);
    assert_eq!(bodies[0]["token"], "an");
}

#[tokio::test]
async fn stops_at_first_rejected_request() {
    let server = mock(vec![(204, None), (403, None)]).await;
    let reporter = PlaytimeReporter::with_endpoint(&server.url, Duration::ZERO);
    let (http, mut acct) = (reqwest::Client::new(), account());
    let mut callbacks = 0;

    let out = reporter
        .submit_games(&http, &mut acct, &identity(), &games(120), 1000, |_, _| callbacks += 1)
        .await;

    assert_eq!(out, BatchOutcome { accepted: 50, stopped_at: Some((2, 403)) });
    assert_eq!(callbacks, 1);
    assert_eq!(server.bodies.lock().unwrap().len(), 2, "no third request after a rejection");
}

#[tokio::test]
async fn honours_retry_after_on_rate_limit() {
    let server = mock(vec![(429, Some("retry-after: 1"))]).await;
    let reporter = PlaytimeReporter::with_endpoint(&server.url, Duration::ZERO);
    let (http, mut acct) = (reqwest::Client::new(), account());

    let started = Instant::now();
    let out = reporter.submit_games(&http, &mut acct, &identity(), &games(3), 1000, |_, _| {}).await;

    assert_eq!(out.accepted, 3);
    assert!(started.elapsed() >= Duration::from_millis(900), "waited for Retry-After");
    assert_eq!(server.bodies.lock().unwrap().len(), 2, "one retry");
}

#[tokio::test]
async fn unreachable_endpoint_reports_status_zero() {
    let reporter = PlaytimeReporter::with_endpoint("http://127.0.0.1:1/science", Duration::ZERO);
    let (http, acct) = (reqwest::Client::new(), account());
    let events = reporter.session_events(&games(1)[0], 1000, &acct, &identity());
    // Two backoff sleeps (2s + 4s) before the final attempt gives up.
    assert_eq!(reporter.submit_events(&http, &events, &acct, &identity()).await, 0);
}
