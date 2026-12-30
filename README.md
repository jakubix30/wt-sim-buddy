# WT Sim Tracker RS

**Language:** [English](README.md) | [Polski](README.pl.md)

Ultra-lightweight native **Rust + Win32 + `Windows.Media.Ocr`** tracker for **War Thunder Simulator Battles (Enduring Confrontation)** — zero Python, zero OpenCV, zero ONNXRuntime, zero PowerShell.

A single standalone `.exe` (**~383 KB**, including the embedded MP3 alert sound!).

## Preview

| 15-min Useful Actions Overlay | Mini-map + Event Points Calculator |
| :---: | :---: |
| ![In-game overlay](docs/images/overlay-ingame.png) | ![Mini-map and event tracker](docs/images/minimap-overlay.png) |

## Features

- **15:00 Cycle Timer (Useful Actions):**
  - Automatically detects the spawn menu (`Do boju!`) via native in-process `Windows.Media.Ocr` to pause/start the timer.
  - Detects player deaths via `http://127.0.0.1:8111/hudmsg`.
  - When `15:00` expires, it **automatically** logs the cycle to CSV, plays an alert sound, sets the new baseline to the latest score, and immediately restarts a fresh `15:00` countdown.
- **Scoreboard OCR (`Tab`):**
  - Waits `100ms` after `Tab`, locates the player's orange-highlighted scoreboard row, and reads the score via `Windows.Media.Ocr`.
- **Event Tracker (SB ×2.3 × plane rank):**
  - Shows calculated event points above the timer: `EV +<cycle_pts> (<total_pts>) [<rank>]`.
- **Mini-map Snapshot (`M`):**
  - Captures the tactical map crop and displays it as a semi-transparent, click-through overlay above the timer.
  - Live size (`PgUp`/`PgDn`) and opacity (`Ctrl+PgUp`/`Ctrl+PgDn`) adjustments.
- **Sound Alerts (embedded MP3):**
  - Plays a sound when reaching the target score (`600+`), at `2:00`, at `0:30`, and when the `15:00` cycle finishes.
  - The audio file is embedded directly in the binary (`assets/alert.mp3`), with optional custom file path in config and `Beep` fallback.
- **Dynamic Timer Colors:**
  - Green — normal flight
  - Yellow — `<= 2:00` remaining (below target)
  - Red — `<= 0:30` remaining
  - Gold — target reached (`600+`)
- **System Tray + DPI-Scaled Settings UI:**
  - Right-click or double-click the tray icon to access the menu and native Settings window (nickname, target score, aircraft rank, mode multiplier, mini-map size/opacity, toggles, sound test, and **live editing of all 11 hotkeys**).
- **CSV Cycle Logging:**
  - Appends completed/ended cycles (`15m_end`, `death`, `menu`, `manual_reset`) to `wt_sim_cycles.csv`.
- **Auto-Hide Outside Game:**
  - Both the timer overlay and mini-map are automatically hidden when War Thunder loses focus (Alt+Tab).

## Event Multipliers (SB ×2.3)

![Event multiplier table](docs/images/event-table.png)

| Aircraft Rank | Rank Multiplier | 600 pts (SB ×2.3) | 1000 pts (SB ×2.3) |
| :--- | :---: | :---: | :---: |
| `I-IV` | `x0.9` | 1242 pts | 2070 pts |
| `V` | `x1.0` | 1380 pts | 2300 pts |
| `VI` | `x1.1` | 1518 pts | 2530 pts |
| `VII-IX` | `x1.2` | 1656 pts | 2760 pts |

## Default Hotkeys

All hotkeys can be customized live in **Settings** (right-click or double-click the tray icon):

| Key | Action |
| :--- | :--- |
| `Tab` | Read scoreboard score (OCR) |
| `Delete` | Reset `15:00` cycle and set new baseline |
| `Shift+Delete` | Reset baseline to `0` |
| `Alt+Delete` | Exit application |
| `M` | Capture mini-map snapshot |
| `Insert` | Toggle mini-map visibility |
| `End` | Cycle aircraft rank (`I-IV` → `V` → `VI` → `VII-IX`) |
| `PgUp` / `PgDn` | Increase / decrease mini-map size (`±40px`) |
| `Ctrl+PgUp` / `Ctrl+PgDn` | Increase / decrease mini-map opacity |

## Configuration (`wt_sim_tracker_config.json`)

Created automatically next to the `.exe`:

```json
{
  "nick": "jakubix30",
  "target_points": 600,
  "event_mode_mult": 2.3,
  "event_rank": "I-IV",
  "show_event_points": true,
  "sound_enabled": true,
  "sound_path": "embedded",
  "minimap_enabled": true,
  "minimap_size": 320,
  "minimap_opacity": 185,
  "map_crop": [0.354, 0.172, 0.835, 0.942],
  "log_cycles": true
}
```

## Requirements

- Windows 10 / 11
- Windows OCR language pack matching your game language (currently configured for Polish `Do boju!` menu detection)
- War Thunder running in *Fullscreen Windowed* / *Borderless* mode (so overlays render above the game)

## Build from Source

```powershell
cargo build --release
```

Output binary: `target/release/wt_sim_tracker_rs.exe`.

CLI flags:
- `--debug` — verbose OCR logs in console
- `--nick <NICK>` — override and save nickname in config
- `--help` — show options and hotkeys

## License

[MIT](LICENSE)
