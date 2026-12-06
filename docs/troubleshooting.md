# Troubleshooting

## Go Live Streamer shows `Gateway read error: Space limit exceeded`
Fixed in `v1.0.1+`: Discord's `READY` payload can exceed `16 MiB` (`26+ MB` on large accounts). Update to the latest release so `max_message_size` is unbounded.

## Watch Stream is blank (only VC hover preview shows)
- Ensure `ffmpeg` is installed and on `PATH` (`ffmpeg -version`).
- On Windows: `winget install --id Gyan.FFmpeg --exact`, then reopen your terminal.
- Check `LogBox` for `ffmpeg H.264 video feed started` and `Streaming live H.264 frames`.

## GitHub Device Login asks every launch
Fixed in `v1.0.1+`: `github_token` is now persisted encrypted in `session.json`. Make sure you run `badgeupgrader` from the same folder (or keep `BADGEUPGRADER_DIR` consistent), and verify you have both **starred** `itzzhazzy/BadgeUpgrader` and **followed** `itzzhazzy`.

## Taskbar shows Terminal icon instead of BadgeUpgrader icon
Windows Terminal (`wt.exe`) controls its own window/taskbar icon for all CLI tabs. Launching `badgeupgrader.exe` in classic `conhost.exe` or via a desktop shortcut shows the embedded BadgeUpgrader icon.

## HTTP `403` / `401` on Game Time or Variety
- `401`: Re-enter your Discord token in **Credentials & Storage**.
- `403`: Use **Credentials & Storage → Fetch Fresh Base Cookie** (or paste a fresh `cf_clearance` cookie header).
