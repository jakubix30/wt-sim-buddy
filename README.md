# WT Sim Buddy

**Language:** [English](README.md) | [Polski](README.pl.md)

Ultra-lightweight native **Rust + Win32 + `Windows.Media.Ocr`** companion for **War Thunder Simulator Battles (Enduring Confrontation)** — zero Python, zero OpenCV, zero ONNXRuntime, zero PowerShell.

A single standalone `.exe` (**~558 KB**, including the embedded MP3 alert sound and 684-aircraft bombing database!).

## Preview

| Cockpit HUD + Mini-map | Press Tab + Bomb Counter |
| :---: | :---: |
| ![Cockpit HUD and mini-map](docs/images/cockpit-hud.png) | ![HUD Press Tab and bombs](docs/images/hud-press-tab.png) |

| DPI-Scaled Settings UI |
| :---: |
| ![Settings UI](docs/images/settings-ui.png) |

## Features

- **15:00 Cycle Timer (Useful Actions):**
  - Automatically detects the spawn menu (`Do boju!`) via native in-process `Windows.Media.Ocr` to pause/start the timer.
  - Detects player deaths via `http://127.0.0.1:8111/hudmsg` and resets the baseline for the next life.
  - When `15:00` expires, it **automatically** logs the cycle to CSV, plays an alert sound, sets the new baseline to the latest score, and restarts a fresh `15:00` countdown.
  - Shows `Wciśnij Tab <MM:SS>` before the first score read.
  - Dynamic timer colors: Green (normal), Yellow (`<= 2:00`), Red (`<= 0:30`), Gold (`target reached`).
- **Scoreboard OCR (`Tab`) + Reward `%` Curve:**
  - Waits `100ms` after `Tab`, locates the orange-highlighted player row, and reads the score via `Windows.Media.Ocr`.
  - Displays empirical SB EC Useful Actions reward `%` right next to your score (`200=54%`, `300=67%`, `400=76%`, `500=82%`, `600=86%`, `800=90%`, `900=91%`, `1050+=92%` cap).
  - Spurious OCR `0` readings are ignored when a positive score is already tracked.
- **Event Tracker (SB ×2.3 × Rank) + SL/RP Estimator:**
  - Displays event points above the timer: `EV +<cycle_pts> (<total_pts>) [<rank>]`.
  - Optional `SL/min` and `RP/min` fields in Settings estimate earnings per 15-min cycle (`~SL` / `~RP`).
- **Automatic Aircraft Detection & Base Bombing Calculator (684 Aircraft):**
  - Detects your aircraft from `/indicators` (`type`, highest priority), `Tab` scoreboard OCR, and `/hudmsg`.
  - Auto-switches your **Event Rank** (`I-IV`, `V`, `VI`, `VII-IX`) based on the detected aircraft.
  - Shows **SB BR**, **base count / HP tier** (`4 bases` / `3 bases` + optional match BR override), **bombs per base**, and **total TNT kg**.
  - **Built-in GitHub auto-updater** (via Windows `curl.exe`) checks `pablitoessasito/wt-bombing-calculator` on startup and updates `aircraft_db.tsv` when new data is published (falls back to embedded DB offline).
- **Bomb Drop Macro (`bomby.ahk` port via Win32 `SendInput`):**
  - Sends `N` scancode-accurate presses (`KEYEVENTF_SCANCODE`) of your chosen key (default `Space`) inside War Thunder only.
  - Distinguishes **`NumpadEnter`** from regular **`Enter`** via a lightweight `WH_KEYBOARD_LL` hook (`LLKHF_EXTENDED`).
  - Displays armed count on the HUD (`| 3xSpace`) when enabled.
- **Mini-map Snapshot Overlay:**
  - Captures the tactical map crop on `M` (with optional **`Live while holding M`** mode that updates every `250ms` and rolls back to the **second-to-last frame** on release to avoid capturing the closing animation).
  - Single-key cycling for **Size** (`240→320→400→480→560px`), **Opacity** (`25→50→75→100%`), and **Image Zoom** (`100→150→200→300%`), plus **Pause** hotkey to freeze your zoomed frame.
- **Sound Alerts (embedded MP3):**
  - Plays at target (`600+`), `2:00`, `0:30`, and `15:00` cycle end (`assets/alert.mp3` compiled into `.exe`, custom path supported, `Beep` fallback).
- **System Tray + DPI-Scaled Auto-Save Settings UI:**
  - Right-click or double-click the tray icon to open Settings (not always-on-top so it hides cleanly behind other windows).
  - **All changes auto-save live.**
  - **Click-to-capture hotkeys** with standalone `Shift`/`Ctrl`/`Alt` support; press **`Esc`** to clear/unassign any binding.
  - **Manual recovery overrides** (`Ustaw timer`, `Ustaw pkt`) in case you need to fix the timer or score mid-match.
- **CSV Cycle Logging:**
  - Logs completed/ended cycles (`15m_end`, `death`, `menu`, `manual_reset`) including `reward_pct`, `est_sl_landing`, and `est_rp_landing` to `wt_sim_cycles.csv`.

## Event Multipliers (SB ×2.3)

![Event multiplier table](docs/images/event-table.png)

| Aircraft Rank | Rank Multiplier | 600 pts (SB ×2.3) | 1000 pts (SB ×2.3) |
| :--- | :---: | :---: | :---: |
| `I-IV` | `x0.9` | 1242 pts | 2070 pts |
| `V` | `x1.0` | 1380 pts | 2300 pts |
| `VI` | `x1.1` | 1518 pts | 2530 pts |
| `VII-IX` | `x1.2` | 1656 pts | 2760 pts |

## Default Hotkeys

Every hotkey can be rebound by clicking its field in **Settings** (`Esc` clears it):

| Key | Action |
| :--- | :--- |
| `Tab` | Read scoreboard score (OCR) |
| `Delete` | Reset `15:00` cycle and set new baseline |
| `F9` | Reset cycle points (`earned/600 → 0/600`) without resetting timer |
| `Shift+Delete` | Reset baseline to `0` |
| `Alt+Delete` | Exit application |
| `M` | Capture mini-map snapshot (or hold live when enabled) |
| `Pause` | Pause / resume mini-map refresh |
| `Insert` | Toggle mini-map visibility |
| `End` | Cycle aircraft rank (`I-IV` → `V` → `VI` → `VII-IX`) |
| `PgUp` | Cycle mini-map size (`240/320/400/480/560px`) |
| `PgDn` | Cycle mini-map opacity (`25/50/75/100%`) |
| `Home` | Cycle mini-map image zoom (`100/150/200/300%`) |
| `NumpadEnter` | Trigger bomb drop macro (when enabled) |
| `NumpadAdd` | Toggle bomb macro ON/OFF |

## Requirements

- Windows 10 / 11
- Windows OCR language pack matching your game language (currently tuned for Polish `Do boju!` menu detection)
- War Thunder running in *Fullscreen Windowed* / *Borderless* mode

## Build from Source

```powershell
cargo build --release
```

Output binary: `target/release/wt-sim-buddy.exe`.

CLI flags:
- `--debug` — verbose OCR / map logs
- `--nick <NICK>` — override and save nickname in config
- `--help` — show options and hotkeys

## Credits & Data Sources

- Base bombing & aircraft data: [wt-bombing-calculator](https://github.com/pablitoessasito/wt-bombing-calculator)
- SB EC Useful Actions reward curve: [Gaijin issue BCFdF5ngLqtR](https://community.gaijin.net/issues/p/warthunder/i/BCFdF5ngLqtR)

## License

[MIT](LICENSE)
