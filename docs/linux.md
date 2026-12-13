# Linux Guide

## Quick Install

```sh
curl -fsSL https://github.com/itzzhazzy/BadgeUpgrader/releases/latest/download/install.sh | sh
```

- Installs `badgeupgrader` to `~/.local/bin/badgeupgrader`.
- Verifies `SHA256SUMS` before writing anything and skips re-downloading if already up to date.
- Make sure `~/.local/bin` is on your `PATH`.

## Optional Packages

| Package | Purpose | Install (Debian/Ubuntu) |
|---|---|---|
| `libsecret-tools` (`secret-tool`) | Store tokens in your desktop keyring instead of `0600` file fallback | `sudo apt install -y libsecret-tools` |
| `wl-copy` / `xclip` / `xsel` | Copy GitHub device code & DevTools token snippet to clipboard | `sudo apt install -y wl-clipboard` or `xclip` |
| `ffmpeg` | Stream live `320×180 @ 10fps` H.264 video frames during Go Live | `sudo apt install -y ffmpeg` |

## Daily Game Time (`cron`)

From **Game Time → Install Daily Task**, BadgeUpgrader adds a `crontab` entry marked `# BadgeUpgrader Game Time` running `badgeupgrader --run-gametime` at your chosen `HH:MM`.
