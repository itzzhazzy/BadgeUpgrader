<div align="center">

<img src="assets/icon.png?v=2" alt="BadgeMaster" width="180" />

# BadgeMaster

**Discord badge leveling in Rust: Game Time, Game Variety, Go Live streaming & DAVE Watcher.**

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2024%20Edition-A855F7?style=for-the-badge&logo=rust&logoColor=white&labelColor=1a1a1a" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-A855F7?style=for-the-badge&labelColor=1a1a1a" alt="Windows | Linux" />
  <img src="https://img.shields.io/badge/stack-tokio%20%7C%20crossterm%20%7C%20davey-7C3AED?style=for-the-badge&labelColor=1a1a1a" alt="tokio | crossterm | davey" />
  <a href="https://github.com/itzzhazzy/BadgeMaster/stargazers">
    <img src="https://img.shields.io/github/stars/itzzhazzy/BadgeMaster?style=for-the-badge&logo=github&logoColor=white&color=A855F7&labelColor=1a1a1a" alt="GitHub stars" />
  </a>
</p>

<p align="center">
  <img src="https://github.com/mezotv/discord-badges/raw/main/assets/game-time/eternal.svg" alt="Game Time icon" height="20" />
  <img src="https://img.shields.io/badge/Game%20Time-Supported-A855F7?style=flat-square&labelColor=1a1a1a" alt="Game Time" />
  <img src="https://github.com/mezotv/discord-badges/raw/main/assets/game-variety/universalist.svg" alt="Game Variety icon" height="20" />
  <img src="https://img.shields.io/badge/Game%20Variety-Supported-A855F7?style=flat-square&labelColor=1a1a1a" alt="Game Variety" />
  <img src="https://github.com/mezotv/discord-badges/raw/main/assets/streaming/phenomenon.svg" alt="Streaming icon" height="20" />
  <img src="https://img.shields.io/badge/Go%20Live%20Streaming-Supported-A855F7?style=flat-square&labelColor=1a1a1a" alt="Go Live Streaming" />
</p>

</div>

---

## Features

- **24-bit Rich Terminal UI**: Centered banner, keyboard-driven menus, responsive panels with ANSI-preserving line wrapping, live rolling `LogBox` panels, and 5 built-in themes (`Royal Purple` default, `Blossom Pink`, `Obsidian Gold`, `HypeSquad`, `Midnight Cyan`).
- **Game Time (Endpoint & Scheduler)**: Sends playtime across the detectable catalog (`0.472h` per title, up to Discord's `24h`/day cap) with no Discord desktop app required. Run batches manually or install a daily Windows Task Scheduler / Linux `cron` job (`--run-gametime`).
- **Game Variety**: Configurable short-session catalog runner across Discord's detectable titles.
- **Go Live Streamer**: Headless Go Live session runner with streaming tier tracking, configurable intervals/breaks, and voice channel selection.
- **Watcher (Alt + DAVE)**: Alt-account voice & stream viewer built with native Rust DAVE (`davey`) end-to-end encryption.
- **HypeSquad Picker**: Join or leave a HypeSquad house (Bravery, Brilliance, Balance) directly from the terminal.
- **Inspect Profile & Badges**: View your active Discord profile and unlocked badges.
- **Encrypted Local Storage**: Keeps Discord tokens, clearance cookies, analytics tokens, and GitHub tokens encrypted at rest using Windows DPAPI + user ACLs or Linux `secret-tool` (`libsecret`).

---

## Quick run

**Windows (PowerShell):**

```powershell
irm https://github.com/itzzhazzy/BadgeMaster/releases/latest/download/install.ps1 | iex
```

**Linux:**

```sh
curl -fsSL https://github.com/itzzhazzy/BadgeMaster/releases/latest/download/install.sh | sh
```

The installer downloads the latest prebuilt binary into `%LOCALAPPDATA%\BadgeMaster` (Windows) or `~/.local/share/BadgeMaster` (Linux), verifies `SHA256SUMS` before installing, and preserves your existing `session.json`.

### Update

Close BadgeMaster and run the install command again. Your saved tokens, settings, themes, and progress are kept intact.

### Verified / pinned installs

Pin a specific release tag or inspect the installer before running:

```powershell
$env:BADGEMASTER_TAG = "v0.1.0"
irm https://github.com/itzzhazzy/BadgeMaster/releases/download/v0.1.0/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

```sh
curl -fsSLO https://github.com/itzzhazzy/BadgeMaster/releases/download/v0.1.0/install.sh
less install.sh
BADGEMASTER_TAG=v0.1.0 sh install.sh
```

---

## Build from Source

Requires the Rust toolchain (`cargo`):

```sh
cargo build --release -p badgemaster
./target/release/badgemaster
```

---

## Usage

On first launch:
1. **GitHub Verification**: Opens GitHub Device Login in your browser (and copies the code to your clipboard) to verify you have starred `itzzhazzy/BadgeMaster` and followed `itzzhazzy`.
2. **Discord Account Setup**: Copies the console token snippet to your clipboard and guides you through pasting your masked Discord token and `cf_clearance` cookie.

| Menu option | What it does |
|---|---|
| Game Time (Endpoint & Scheduler) | Run today's 24h Game Time batch or manage the daily scheduled task |
| Game Variety | Run short sessions across detectable games |
| Go Live Streamer | Start headless Go Live sessions and track your Streaming tier |
| Start Watcher (Alt + DAVE) | Join a voice channel with an alt account using DAVE encryption |
| HypeSquad Picker | Join or leave Bravery, Brilliance, or Balance |
| Inspect Profile & Badges | Display your account info and current badges |
| Credentials & Storage | Update token, `cf_clearance` cookie, fingerprint, or clear state |
| Theme Changer | Switch between `Blossom Pink`, `Obsidian Gold`, `HypeSquad`, and `Midnight Cyan` |
| Exit | Leave BadgeMaster cleanly |

### Headless Game Time

Run today's Game Time batch directly without opening the interactive UI (used by the daily scheduler):

```sh
badgemaster --run-gametime
```

---

## Architecture

| Path | Purpose |
|---|---|
| `crates/app/src/main.rs` | Interactive menus, first-run GitHub & Discord setup, CLI `--run-gametime` |
| `crates/app/src/tui.rs` | 24-bit ANSI terminal renderer, centered boxes, `LogBox`, wide-char & ANSI wrapping |
| `crates/app/src/themes.rs` | Theme palettes (`Blossom Pink`, `Obsidian Gold`, `HypeSquad`, `Midnight Cyan`) |
| `crates/core/src/discord.rs` | Discord API client, runtime properties, detectable games catalog |
| `crates/core/src/gametime.rs` | Endpoint Game Time runner & daily scheduler (`schtasks` / `cron`) |
| `crates/core/src/streamer.rs` | Go Live session manager & tier calculations |
| `crates/core/src/watcher.rs` | Alt-account voice gateway & DAVE (`davey`) encryption |
| `crates/core/src/hypesquad.rs` | HypeSquad house join/leave API |
| `crates/core/src/github.rs` | GitHub OAuth Device Flow + star & follow verification |
| `crates/core/src/session.rs` | Session persistence & progress tracking (`session.json`) |
| `crates/core/src/secret_store.rs` | Windows DPAPI / Linux keyring (`secret-tool`) secret encryption |

---

## Game Time

Discord counts at most `24h` of Game Time per day.

- **Manual batch:** Submits `0.472h` per detectable title directly to Discord's `/science` endpoint — no Discord desktop app required.
- **Daily task:** Installs a Windows Task Scheduler or Linux `cron` job (`badgemaster --run-gametime`) that resumes from `GameTime/gametime_auto.json` each day until all titles are submitted.

## Streaming requirements

For Go Live stream time to count:

1. A second account (or your **Watcher** alt) must sit in the same voice channel. Streaming alone in an empty channel is not counted.
2. **Use data to personalize my Discord experience** must be enabled (`User Settings > Data & Privacy`).

If you leave Guild ID and Channel ID blank (`auto`), BadgeMaster picks a voice channel from a server you are already in.

## Notes

- Badge progress on Discord typically syncs within 24–48 hours.
- The GitHub login requests no write scopes (public read-only check for star & follow).

## Disclaimer

For educational purposes only. This tool uses a user token and sends generated telemetry and streaming activity, which violates Discord's Terms of Service. Accounts using it can be banned. Use at your own risk. This project is not affiliated with Discord.
