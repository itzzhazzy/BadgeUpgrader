mod themes;
mod tui;

use badgeupgrader_core::{
    account::AccountRecord,
    discord::{
        catalog,
        clock::now_sec,
        identity::{ClientIdentity, bootstrap_cookies, cookie_from_paste, normalize_token},
        profile::{self, ensure_analytics_token},
        ranks::standing_for,
        reporter::PlaytimeReporter,
    },
    playtime::{self, EndpointProgress},
    github,
    houses::{self, House},
    reqwest,
    secret_store,
    golive::{self, GoLiveStats},
    updater,
    viewer,
};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use themes::{Palette, RESET, ThemeKind, fg, fg_bold};

const VARIETY_HOURS_DEFAULT: f64 = 1.0;
const TOKEN_SNIPPET: &str = "copy(((w=webpackChunkdiscord_app).push([[Symbol()],{},o=>{try{Object.values(o.c).some(e=>e.exports?.setToken&&(w.t=e.exports.getToken()))}catch{}}]),w.t))";

#[tokio::main]
async fn main() {
    let client = reqwest::Client::new();
    let mut state = AccountRecord::load();

    if std::env::args().any(|a| a == "--run-gametime") {
        if let Err(e) = playtime::run_endpoint_batch(&client, &mut state, |m| println!("{m}")).await {
            eprintln!("GameTime error: {e}");
            std::process::exit(1);
        }
        return;
    }

    let mut theme = ThemeKind::from_name(&state.theme);
    updater::cleanup_old_binary();
    tui::enter_ui();
    if ensure_update_check(&client, theme.palette()).await {
        tui::leave_ui();
        return;
    }
    if !ensure_github_gate(&client, &mut state, theme.palette()).await {
        tui::leave_ui();
        return;
    }
    ensure_first_run_setup(&client, &mut state, theme.palette()).await;

    loop {
        let p = theme.palette();
        let gt = EndpointProgress::load();
        let stats = GoLiveStats::load();
        let total_hrs = state.total_stream_hours_claimed.max(stats.hours);
        let standing = standing_for(total_hrs);
        let (tier_lvl, tier_name) = (standing.level(), standing.name());
        let tok_status = if state.token.is_empty() { "no token" } else { "token saved" };
        let sub = format!(
            "{} · {:.1}h GameTime · Stream Tier {} ({}) · Theme: {}",
            tok_status,
            gt.hours.max(state.total_hours_claimed),
            tier_lvl,
            tier_name,
            theme.name()
        );

        let choice = tui::arrow_menu(
            p,
            "Main Menu",
            &[
                "Game Time (Endpoint & Scheduler)",
                "Game Variety",
                "Go Live Streamer",
                "Start Watcher (Alt + DAVE)",
                "HypeSquad Picker",
                "Inspect Profile & Badges",
                "Credentials & Storage",
                "Theme Changer",
                "Exit",
            ],
            &sub,
        );

        match choice {
            Some(0) => menu_gametime(&client, &mut state, p).await,
            Some(1) => menu_variety(&client, &mut state, p).await,
            Some(2) => menu_streamer(&client, &mut state, p).await,
            Some(3) => menu_watcher(&mut state, p).await,
            Some(4) => menu_hypesquad(&client, &state, p).await,
            Some(5) => menu_profile(&client, &state, p).await,
            Some(6) => menu_credentials(&client, &mut state, p).await,
            Some(7) => {
                if let Some(new_theme) = menu_theme(p, theme) {
                    theme = new_theme;
                    state.theme = theme.name().to_string();
                    let _ = state.save();
                }
            }
            Some(8) | None => {
                tui::leave_ui();
                break;
            }
            _ => {}
        }
    }
}

async fn ensure_update_check(client: &reqwest::Client, p: Palette) -> bool {
    let cur = env!("CARGO_PKG_VERSION");
    let Some(latest) = updater::check_latest_version(client, cur).await else {
        return false;
    };

    let sub = format!("New version available: v{cur} -> {latest}");
    match tui::arrow_menu(
        p,
        "Update Available",
        &[
            "Update Now (verify SHA256 & restart)",
            "Skip for Now",
        ],
        &sub,
    ) {
        Some(0) => {
            tui::draw_header(p, &format!("Updating to {latest}"));
            tui::info(p, "update", &format!("downloading {latest} and verifying SHA256SUMS..."));
            match updater::download_and_replace(client, &latest).await {
                Ok(exe) => {
                    tui::ok(p, "update", "verified and installed — restarting...");
                    let _ = std::process::Command::new(&exe).spawn();
                    return true;
                }
                Err(e) => {
                    tui::err(p, "update", &e.to_string());
                    tui::set_available_update(latest);
                    tui::pause(p, "continue anyway");
                }
            }
        }
        _ => {
            tui::set_available_update(latest);
        }
    }
    false
}

async fn ensure_github_gate(client: &reqwest::Client, state: &mut AccountRecord, p: Palette) -> bool {
    tui::draw_header(p, "GitHub Verification");

    let mut token = state.github_token.clone();
    let mut starred_res: Option<bool> = None;
    let mut star_status: u16 = 0;
    let mut star_err: Option<String> = None;

    for _attempt in 0..2 {
        if token.is_empty() {
            let intro = vec![
                "BadgeUpgrader requires GitHub verification before setup:".to_string(),
                format!("1. Star:   https://github.com/{}", github::STAR_REPO),
                format!("2. Follow: https://github.com/{}", github::FOLLOW_USER),
                String::new(),
                "Complete both steps, then continue to GitHub Device Login.".to_string(),
            ];
            tui::panel(p, "GitHub Gate", &intro);
            tui::pause(p, "start GitHub login");

            let dev = match github::start_device_flow(client).await {
                Ok(d) => d,
                Err(e) => {
                    tui::err(p, "github", &e.to_string());
                    tui::pause(p, "exit");
                    return false;
                }
            };

            let copied = tui::copy_to_clipboard(&dev.user_code);
            let opened = github::open_browser(&dev.verification_uri);
            let mut info_lines = vec![
                format!("URL:  {}", dev.verification_uri),
                format!("Code: {}", dev.user_code),
            ];
            if opened && copied {
                info_lines.push("Browser opened and code copied to clipboard — paste & authorize.".to_string());
            } else if opened {
                info_lines.push("Browser opened — enter the code above and authorize.".to_string());
            } else if copied {
                info_lines.push("Code copied to clipboard — open the URL above and paste it.".to_string());
            } else {
                info_lines.push("Open the URL above in your browser and enter the code.".to_string());
            }

            tui::draw_header(p, "GitHub Device Login");
            tui::panel(p, "Authorize BadgeUpgrader", &info_lines);
            println!();
            tui::info(p, "github", "waiting for you to approve in the browser...");

            match github::poll_device_token(client, &dev.device_code, dev.interval, dev.expires_in).await {
                Ok(t) => {
                    token = t;
                    state.github_token = token.clone();
                    let _ = state.save();
                }
                Err(e) => {
                    tui::err(p, "github", &e.to_string());
                    tui::pause(p, "exit");
                    return false;
                }
            }
        } else {
            tui::info(p, "github", "checking repo star & follow...");
        }

        let (s, st, err) = github::check_star(client, &token).await;
        starred_res = s;
        star_status = st;
        star_err = err;
        if st != 401 {
            break;
        }
        state.github_token.clear();
        let _ = state.save();
        token.clear();
    }

    match starred_res {
        None => {
            let reason = star_err.unwrap_or_else(|| format!("HTTP {star_status}"));
            tui::err(p, "star", &format!("could not verify star ({reason})."));
            tui::pause(p, "exit");
            return false;
        }
        Some(false) => {
            tui::err(
                p,
                "star",
                &format!(
                    "you have not starred {}. Star https://github.com/{} and run BadgeUpgrader again.",
                    github::STAR_REPO,
                    github::STAR_REPO
                ),
            );
            tui::pause(p, "exit");
            return false;
        }
        Some(true) => {}
    }

    let (followed, login, fst, ferr) = github::check_follow(client, &token).await;
    match followed {
        None => {
            let reason = ferr.unwrap_or_else(|| format!("HTTP {fst}"));
            tui::err(p, "follow", &format!("could not verify follow ({reason})."));
            tui::pause(p, "exit");
            return false;
        }
        Some(false) => {
            tui::err(
                p,
                "follow",
                &format!(
                    "you are not following {}. Follow https://github.com/{} and run BadgeUpgrader again.",
                    github::FOLLOW_USER,
                    github::FOLLOW_USER
                ),
            );
            tui::pause(p, "exit");
            return false;
        }
        Some(true) => {}
    }

    if !login.is_empty() && login != state.github_user {
        state.github_user = login.clone();
        let _ = state.save();
    }

    tui::ok(p, "star", &format!("verified ({})", github::STAR_REPO));
    tui::ok(p, "follow", &format!("verified ({})", github::FOLLOW_USER));
    true
}

async fn ensure_first_run_setup(client: &reqwest::Client, state: &mut AccountRecord, p: Palette) {
    if state.token.is_empty() {
        tui::draw_header(p, "First-Time Setup");
        let copied = tui::copy_to_clipboard(TOKEN_SNIPPET);
        let mut guide = vec![
            "1. Open https://discord.com/app in your browser and log in.".to_string(),
            "2. Press Ctrl+Shift+I (F12) -> Console tab.".to_string(),
            if copied {
                "3. Snippet copied to clipboard! Type 'allow pasting' if asked, then Ctrl+V + Enter.".to_string()
            } else {
                "3. Paste the console snippet from Credentials -> Enter to copy your token.".to_string()
            },
            "4. Paste your token below (input is masked with *).".to_string(),
        ];
        if !copied {
            guide.push(format!("   Snippet: {TOKEN_SNIPPET}"));
        }
        tui::panel(p, "Discord Account Setup", &guide);
        println!();

        for attempt in 1..=3 {
            let raw = tui::masked_input(p, "Discord Token (Enter to skip)");
            if raw.is_empty() {
                tui::info(p, "setup", "skipped — you can add your token anytime in Credentials & Storage");
                tui::pause(p, "continue to menu");
                break;
            }
            let cleaned = normalize_token(&raw);
            let ctx = ClientIdentity::establish(client).await;
            match profile::fetch_analytics_token(client, &cleaned, &ctx.properties_b64).await {
                Ok((cred, user)) => {
                    state.token = cleaned;
                    state.analytics_token = cred;
                    state.fetched_at = now_sec();
                    let _ = state.save();
                    tui::ok(p, "account", &format!("logged in as @{} ({})", user.username, user.id));
                    break;
                }
                Err(e) => {
                    tui::err(p, &format!("attempt {attempt}/3"), &e.to_string());
                    if attempt == 3 {
                        tui::pause(p, "continue to menu");
                    }
                }
            }
        }
    }

    if !state.token.is_empty() && state.cookie.is_empty() {
        tui::info(p, "cookie", "fetching base cookie from discord.com...");
        let c = bootstrap_cookies(client).await;
        if !c.is_empty() {
            state.cookie = c;
            let _ = state.save();
            tui::ok(p, "cookie", "saved automatically");
        } else {
            tui::info(p, "cookie", "could not auto-fetch; if requests get 403, paste cookie in Credentials");
        }
        tui::pause(p, "open main menu");
    }
}

async fn menu_gametime(client: &reqwest::Client, state: &mut AccountRecord, p: Palette) {
    loop {
        let gt = EndpointProgress::load();
        let sub = format!(
            "{} titles · {:.1}h total · {:.1}h/{:.0}h today",
            gt.games,
            gt.hours,
            gt.hours_today(),
            playtime::DAILY_HOURS_CAP
        );
        match tui::arrow_menu(
            p,
            "Game Time",
            &[
                "Run Today's Batch Now",
                "Install Daily Task (Task Scheduler / cron)",
                "Remove Daily Task",
                "Show Progress Details",
                "Back",
            ],
            &sub,
        ) {
            Some(0) => {
                let mut lb = tui::LogBox::new(p, "Game Time", "Submitting daily batch", 10);
                match playtime::run_endpoint_batch(client, state, |m| lb.push_info("gametime", &m)).await {
                    Ok((done, failed)) => {
                        if failed {
                            lb.push_err("gametime", &format!("stopped with {done} submitted"));
                        } else {
                            lb.push_ok("gametime", &format!("{done} title(s) submitted"));
                        }
                    }
                    Err(e) => lb.push_err("gametime", &e.to_string()),
                }
                tui::pause(p, "go back");
            }
            Some(1) => {
                tui::draw_header(p, "Game Time — Scheduler");
                let raw = tui::prompt_line(p, &format!("Time of day HH:MM [{}]", playtime::DEFAULT_RUN_TIME));
                let when = if raw.is_empty() { playtime::DEFAULT_RUN_TIME } else { &raw };
                match playtime::install_schedule(when) {
                    Ok(()) => tui::ok(p, "schedule", &format!("daily task installed at {when}")),
                    Err(e) => tui::err(p, "schedule", &e.to_string()),
                }
                tui::pause(p, "go back");
            }
            Some(2) => {
                tui::draw_header(p, "Game Time — Scheduler");
                match playtime::remove_schedule() {
                    Ok(()) => tui::ok(p, "schedule", "daily task removed"),
                    Err(e) => tui::err(p, "schedule", &e.to_string()),
                }
                tui::pause(p, "go back");
            }
            Some(3) => {
                tui::draw_header(p, "Game Time — Status");
                tui::panel(
                    p,
                    "Progress",
                    &[
                        format!("Titles submitted: {}", gt.games),
                        format!("Total hours:      {:.2}h", gt.hours),
                        format!("Today:            {:.2}h / {:.0}h", gt.hours_today(), playtime::DAILY_HOURS_CAP),
                        format!("Titles left today:{}", gt.titles_left_today()),
                        format!("Last result:      {}", if gt.last_result.is_empty() { "none" } else { &gt.last_result }),
                    ],
                );
                tui::pause(p, "go back");
            }
            _ => return,
        }
    }
}

async fn menu_variety(client: &reqwest::Client, state: &mut AccountRecord, p: Palette) {
    tui::draw_header(p, "Game Variety");
    let hrs_in = tui::prompt_line(p, &format!("Hours per title [{}]", VARIETY_HOURS_DEFAULT));
    let hours: f64 = hrs_in.parse().unwrap_or(VARIETY_HOURS_DEFAULT).clamp(0.1, 24.0);
    let cnt_in = tui::prompt_line(p, "Number of titles [50]");
    let limit: usize = cnt_in.parse().unwrap_or(50).max(1);

    let mut lb = tui::LogBox::new(p, "Game Variety", &format!("{limit} titles · {hours:.2}h each"), 10);
    let ctx = ClientIdentity::establish(client).await;
    if let Err(e) = ensure_analytics_token(client, state, &ctx.properties_b64).await {
        lb.push_err("auth", &e.to_string());
        tui::pause(p, "go back");
        return;
    }

    lb.push_info("catalog", "loading detectable games...");
    let Ok(titles) = catalog::load(client).await else {
        lb.push_err("catalog", "failed to load detectable games");
        tui::pause(p, "go back");
        return;
    };

    let used: std::collections::HashSet<String> = state.used_games.iter().cloned().collect();
    let unused: Vec<_> = titles.into_iter().filter(|t| !used.contains(&t.id)).collect();
    if unused.is_empty() {
        lb.push_ok("variety", "all detectable titles have already been claimed");
        tui::pause(p, "go back");
        return;
    }

    let slice = &unused[..unused.len().min(limit)];
    let reporter = PlaytimeReporter::default();
    let duration_ms = (hours * 3_600_000.0).round() as u64;
    let outcome = reporter
        .submit_games(client, state, &ctx, slice, duration_ms, |account, batch| {
            account.used_games.extend(batch.games.iter().map(|g| g.id.clone()));
            account.total_games_claimed += batch.games.len() as u64;
            account.total_hours_claimed += batch.games.len() as f64 * hours;
            let _ = account.save();
            lb.push_ok(&format!("batch {}", batch.number), &format!("{}/{} accepted", batch.accepted_total, slice.len()));
        })
        .await;
    if let Some((batch_no, code)) = outcome.stopped_at {
        lb.push_err(&format!("batch {batch_no}"), &format!("HTTP {code}, stopping"));
    }
    let ok_count = outcome.accepted;
    lb.push_ok("done", &format!("finished: {ok_count} titles accepted"));
    tui::pause(p, "go back");
}

async fn menu_streamer(client: &reqwest::Client, state: &mut AccountRecord, p: Palette) {
    tui::draw_header(p, "Go Live Streamer");
    let stats = GoLiveStats::load();
    let total_hrs = state.total_stream_hours_claimed.max(stats.hours);
    let standing = standing_for(total_hrs);
    let (lvl, name) = (standing.level(), standing.name());
    let next_str = standing
        .upcoming
        .map(|r| format!("{total_hrs:.1} / {}h -> Tier {} ({})", r.hours_required, r.level, r.name))
        .unwrap_or_else(|| "Max tier reached".into());
    tui::panel(
        p,
        "Streaming Tier",
        &[
            format!("Current: Tier {lvl} ({name})"),
            format!("Progress: {next_str}"),
            format!("Watcher alt: {}", if state.watcher_token.is_empty() { "not set" } else { "saved" }),
        ],
    );
    println!();
    let g_hint = if state.last_guild_id.is_empty() { "auto" } else { &state.last_guild_id };
    let guild = tui::prompt_line(p, &format!("Guild ID [{g_hint}]"));
    let guild = if guild.is_empty() { state.last_guild_id.clone() } else { guild };
    let c_hint = if state.last_channel_id.is_empty() { "auto" } else { &state.last_channel_id };
    let ch_raw = tui::prompt_line(p, &format!("Voice Channel ID or Link [{c_hint}]"));
    let ch_in = if ch_raw.is_empty() { state.last_channel_id.clone() } else { ch_raw };
    let parsed = golive::parse_voice_channel_ref(&ch_in);
    let channel = if parsed.is_empty() { ch_in } else { parsed };
    let mins: u64 = tui::prompt_line(p, "Duration in minutes (0 = until Esc/q) [60]").parse().unwrap_or(60);

    let w_default = if state.watcher_token.is_empty() { "n" } else { "y" };
    let w_prompt = if state.watcher_token.is_empty() {
        "Run Watcher alt in this session too? [y/N]"
    } else {
        "Run saved Watcher alt in this session too? [Y/n]"
    };
    let w_ans = tui::prompt_line(p, w_prompt);
    let use_watcher = if w_ans.is_empty() {
        w_default == "y"
    } else {
        w_ans.trim().to_ascii_lowercase().starts_with('y')
    };
    if use_watcher && state.watcher_token.is_empty() {
        let raw = tui::masked_input(p, "Watcher Alt Token (Enter to skip)");
        state.watcher_token = normalize_token(&raw);
    }

    state.last_guild_id = guild.clone();
    state.last_channel_id = channel.clone();
    let _ = state.save();

    let stop = Arc::new(AtomicBool::new(false));
    let stop_sig = stop.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        stop_sig.store(true, Ordering::Relaxed);
    });
    let key_handle = tui::spawn_stop_listener(stop.clone());

    let lb = Arc::new(Mutex::new(tui::LogBox::new(p, "Go Live Streamer", "Press Esc or q to stop and return", 10)));

    let mut watcher_task = None;
    if use_watcher && !state.watcher_token.is_empty() {
        let ctx = ClientIdentity::establish(client).await;
        if let Ok((user, _)) = profile::fetch_profile_and_badges(client, &state.token, &ctx.properties_b64).await {
            let w_tok = state.watcher_token.clone();
            let w_stop = stop.clone();
            let w_lb = lb.clone();
            let w_lb_err = lb.clone();
            let w_guild = if guild.is_empty() { None } else { Some(guild.clone()) };
            let w_chan = if channel.is_empty() { None } else { Some(channel.clone()) };
            let w_lg = Arc::new(move |m: String| w_lb.lock().unwrap().push_info("watcher", &m));
            watcher_task = Some(tokio::spawn(async move {
                if let Err(e) = viewer::run_viewer(w_tok, user.id, w_guild, w_chan, w_stop, w_lg).await {
                    w_lb_err.lock().unwrap().push_err("watcher", &e.to_string());
                }
            }));
        }
    }

    let lb_cb = lb.clone();
    let lg = Arc::new(move |m: String| lb_cb.lock().unwrap().push_info("stream", &m));
    if let Err(e) = golive::run_stream_session(state, guild, channel, mins, stop.clone(), lg).await {
        lb.lock().unwrap().push_err("stream", &e.to_string());
    }
    stop.store(true, Ordering::Relaxed);
    if let Some(wt) = watcher_task {
        let _ = wt.await;
    }
    let _ = key_handle.join();
    tui::pause(p, "go back");
}

async fn menu_watcher(state: &mut AccountRecord, p: Palette) {
    tui::draw_header(p, "Watcher (Alt Account + DAVE E2EE)");
    if state.watcher_token.is_empty() {
        let raw = tui::masked_input(p, "Alt Account Token");
        state.watcher_token = normalize_token(&raw);
        let _ = state.save();
    } else {
        tui::info(p, "token", "using saved alt account token");
    }
    let target = tui::prompt_line(p, "Target User ID (main account)");
    let guild = tui::prompt_line(p, "Guild ID (optional, Enter for auto)");
    let channel = tui::prompt_line(p, "Channel ID (optional, Enter for auto)");

    let stop = Arc::new(AtomicBool::new(false));
    let stop_sig = stop.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        stop_sig.store(true, Ordering::Relaxed);
    });
    let key_handle = tui::spawn_stop_listener(stop.clone());

    let lb = Arc::new(Mutex::new(tui::LogBox::new(p, "Watcher (Alt + DAVE)", "Press Esc or q to stop and return", 10)));
    let lb_cb = lb.clone();
    let lg = Arc::new(move |m: String| lb_cb.lock().unwrap().push_info("watcher", &m));
    if let Err(e) = viewer::run_viewer(
        state.watcher_token.clone(),
        target,
        if guild.is_empty() { None } else { Some(guild) },
        if channel.is_empty() { None } else { Some(channel) },
        stop.clone(),
        lg,
    )
    .await
    {
        lb.lock().unwrap().push_err("watcher", &e.to_string());
    }
    stop.store(true, Ordering::Relaxed);
    let _ = key_handle.join();
    tui::pause(p, "go back");
}

async fn menu_hypesquad(client: &reqwest::Client, state: &AccountRecord, p: Palette) {
    let pick = tui::arrow_menu(
        p,
        "HypeSquad Picker",
        &[
            "Join Bravery",
            "Join Brilliance",
            "Join Balance",
            "Leave HypeSquad",
            "Back",
        ],
        "Choose your HypeSquad house",
    );
    let house = match pick {
        Some(0) => Some(House::Bravery),
        Some(1) => Some(House::Brilliance),
        Some(2) => Some(House::Balance),
        Some(3) => None,
        _ => return,
    };
    tui::draw_header(p, "HypeSquad Picker");
    match houses::set_house(client, &state.token, house).await {
        Ok((st, _txt)) if st == 200 || st == 204 => {
            tui::ok(p, "hypesquad", &format!("updated (HTTP {st})"));
        }
        Ok((st, txt)) => tui::err(p, "hypesquad", &format!("HTTP {st}: {txt}")),
        Err(e) => tui::err(p, "hypesquad", &e.to_string()),
    }
    tui::pause(p, "go back");
}

async fn menu_profile(client: &reqwest::Client, state: &AccountRecord, p: Palette) {
    tui::draw_header(p, "Inspect Profile & Badges");
    let ctx = ClientIdentity::establish(client).await;
    match profile::fetch_profile_and_badges(client, &state.token, &ctx.properties_b64).await {
        Ok((user, badges)) => {
            let mut lines = vec![format!("{}Account:{} {} (@{}, ID: {})", fg_bold(p.primary), RESET, user.global_name, user.username, user.id)];
            if badges.is_empty() {
                lines.push(format!("{}No badges returned.{}", fg(p.muted), RESET));
            } else {
                for b in badges {
                    lines.push(format!("{}•{} {} {}({}){}", fg_bold(p.ok), RESET, b.description, fg(p.muted), b.id, RESET));
                }
            }
            tui::panel(p, "Profile & Badges", &lines);
        }
        Err(e) => tui::err(p, "profile", &e.to_string()),
    }
    tui::pause(p, "go back");
}

async fn menu_credentials(client: &reqwest::Client, state: &mut AccountRecord, p: Palette) {
    loop {
        let store = if secret_store::available() { "DPAPI / Keyring" } else { "Plaintext 0600" };
        match tui::arrow_menu(
            p,
            "Credentials & Storage",
            &[
                "Set Discord Account Token (masked)",
                "Fetch Fresh Base Cookie",
                "Paste Cookie Header",
                "Set Executable Fingerprint",
                "Set Watcher Alt Token (masked)",
                "Verify Saved Token",
                "Back",
            ],
            &format!("Storage: {store}"),
        ) {
            Some(0) => {
                tui::draw_header(p, "Set Account Token");
                let raw = tui::masked_input(p, "Discord Token");
                if !raw.is_empty() {
                    state.token = normalize_token(&raw);
                    state.fetched_at = 0;
                    let _ = state.save();
                    tui::ok(p, "token", "saved to encrypted session.json");
                }
                tui::pause(p, "go back");
            }
            Some(1) => {
                tui::draw_header(p, "Fetch Base Cookie");
                let c = bootstrap_cookies(client).await;
                if c.is_empty() {
                    tui::err(p, "cookie", "failed to fetch base cookie");
                } else {
                    state.cookie = c;
                    let _ = state.save();
                    tui::ok(p, "cookie", "fetched and saved");
                }
                tui::pause(p, "go back");
            }
            Some(2) => {
                tui::draw_header(p, "Paste Cookie");
                let raw = tui::prompt_line(p, "Cookie header");
                if !raw.is_empty() {
                    state.cookie = cookie_from_paste(&raw);
                    let _ = state.save();
                    tui::ok(p, "cookie", "saved");
                }
                tui::pause(p, "go back");
            }
            Some(3) => {
                tui::draw_header(p, "Executable Fingerprint");
                let fp = tui::prompt_line(p, "Fingerprint");
                state.fingerprint = fp;
                let _ = state.save();
                tui::ok(p, "fingerprint", "saved");
                tui::pause(p, "go back");
            }
            Some(4) => {
                tui::draw_header(p, "Watcher Alt Token");
                let raw = tui::masked_input(p, "Alt Token");
                if !raw.is_empty() {
                    state.watcher_token = normalize_token(&raw);
                    let _ = state.save();
                    tui::ok(p, "watcher", "saved");
                }
                tui::pause(p, "go back");
            }
            Some(5) => {
                tui::draw_header(p, "Verify Token");
                let ctx = ClientIdentity::establish(client).await;
                match profile::fetch_analytics_token(client, &state.token, &ctx.properties_b64).await {
                    Ok((_, u)) => tui::ok(p, "verify", &format!("valid token for @{} ({})", u.username, u.id)),
                    Err(e) => tui::err(p, "verify", &e.to_string()),
                }
                tui::pause(p, "go back");
            }
            _ => return,
        }
    }
}

fn menu_theme(p: Palette, current: ThemeKind) -> Option<ThemeKind> {
    let names: Vec<&str> = ThemeKind::ALL.iter().map(|t| t.name()).collect();
    let pick = tui::arrow_menu(
        p,
        "Theme Changer",
        &names,
        &format!("Current: {}", current.name()),
    )?;
    ThemeKind::ALL.get(pick).copied()
}
