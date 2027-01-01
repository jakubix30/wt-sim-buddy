//! War Thunder Simulator Battles (EC) - Ultra-lightweight Native Rust Tracker
//! Uses: Win32 BitBlt + native in-process Windows.Media.Ocr + Win32 Layered Overlay
//!       + Mini-map snapshot overlay + Event point calculator + Embedded MP3 sound
//!       + CSV cycle log + System Tray icon + Native Settings Dialog (F8)
//! Zero Python, Zero OpenCV, Zero ONNXRuntime, Zero PowerShell!

use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::{HSTRING, Interface, PCWSTR};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{Buffer, IBuffer};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush, DeleteDC,
    DeleteObject, DrawTextW, FillRect, GetDC, GetDIBits, GetDeviceCaps, InvalidateRect, ReleaseDC,
    SelectObject, SetBkMode, SetTextColor, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, DT_BOTTOM, DT_NOCLIP, DT_RIGHT, DT_SINGLELINE, FW_BOLD, FW_NORMAL, HBRUSH,
    HGDIOBJ, LOGPIXELSX, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::{IBufferByteAccess, RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL,
    VK_DELETE, VK_END, VK_INSERT, VK_MENU, VK_NEXT, VK_PRIOR, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetDlgItem, GetForegroundWindow,
    GetSystemMetrics, GetWindowTextW, KillTimer, LoadCursorW, LoadIconW, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetProcessDPIAware, SetTimer, SetWindowPos, SetWindowTextW,
    SetWindowsHookExW, ShowWindow, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx,
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL,
    CB_SETCURSEL, CBS_DROPDOWNLIST, ES_AUTOHSCROLL, HWND_TOPMOST, IDC_ARROW, IDI_APPLICATION,
    KBDLLHOOKSTRUCT, LWA_ALPHA, LWA_COLORKEY, MF_SEPARATOR, MF_STRING, MSG, PM_REMOVE,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, WH_KEYBOARD_LL, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_PAINT, WM_QUIT, WM_RBUTTONUP, WM_SETFONT,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const EMBEDDED_SOUND: &[u8] = include_bytes!("../assets/alert.mp3");
const EMBEDDED_AIRCRAFT_DB: &str = include_str!("../assets/aircraft_db.tsv");

#[link(name = "winmm")]
extern "system" {
    fn mciSendStringW(
        lpsz_command: *const u16,
        lpsz_return_string: *mut u16,
        cch_return: u32,
        hwnd_callback: *mut std::ffi::c_void,
    ) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn Beep(dw_freq: u32, dw_duration: u32) -> i32;
    fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    fn GetUserDefaultUILanguage() -> u16;
}

static IS_PL: AtomicBool = AtomicBool::new(true);

fn detect_system_is_pl() -> bool {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    (lang_id & 0x03FF) == 0x15 // LANG_POLISH
}

fn update_lang_flag(setting: &str) {
    let pl = match setting.trim().to_ascii_lowercase().as_str() {
        "pl" => true,
        "en" => false,
        _ => detect_system_is_pl(),
    };
    IS_PL.store(pl, Ordering::Relaxed);
}

#[inline]
fn is_pl() -> bool {
    IS_PL.load(Ordering::Relaxed)
}

#[inline]
fn tr<'a>(pl: &'a str, en: &'a str) -> &'a str {
    if is_pl() { pl } else { en }
}

fn default_language() -> String {
    "auto".to_string()
}

#[repr(C)]
#[derive(Default)]
struct SystemTimeWin {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

fn local_timestamp() -> String {
    let mut st = SystemTimeWin::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.w_year, st.w_month, st.w_day, st.w_hour, st.w_minute, st.w_second
    )
}

const VERSION: &str = "0.6.0";
const CYCLE_SECONDS: f64 = 15.0 * 60.0;
const DEFAULT_NICK: &str = "jakubix30";
const DEFAULT_TARGET_POINTS: i32 = 600;
const DEFAULT_EVENT_MODE_MULT: f64 = 2.3; // BS (Simulator Battles)
const DEFAULT_MINIMAP_SIZE: i32 = 320;
const DEFAULT_MINIMAP_OPACITY: u8 = 185;
const DEFAULT_MAP_CROP: [f32; 4] = [0.354, 0.172, 0.835, 0.942]; // Spawn menu 1:1 square on 16:10
const WT_ADDR: &str = "127.0.0.1:8111";
const VK_M: i32 = 0x4D;

// Custom window messages
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_OPEN_SETTINGS: u32 = WM_APP + 2;

// Tray menu IDs
const IDM_SETTINGS: usize = 1001;
const IDM_CAPTURE_MAP: usize = 1002;
const IDM_TOGGLE_MAP: usize = 1003;
const IDM_RESET_TIMER: usize = 1004;
const IDM_TOGGLE_SOUND: usize = 1005;
const IDM_OPEN_CSV: usize = 1006;
const IDM_EXIT: usize = 1007;
const IDM_TOGGLE_BOMB: usize = 1008;
const IDM_PAUSE_MAP: usize = 1009;

// Settings dialog control IDs
const IDC_NICK: i32 = 2001;
const IDC_TARGET: i32 = 2002;
const IDC_ERA: i32 = 2003;
const IDC_MODE_MULT: i32 = 2004;
const IDC_MAP_SIZE: i32 = 2005;
const IDC_MAP_OPACITY: i32 = 2006;
const IDC_CHK_EVENT: i32 = 2007;
const IDC_CHK_SOUND: i32 = 2008;
const IDC_CHK_MINIMAP: i32 = 2009;
const IDC_CHK_CSV: i32 = 2010;
const IDC_BTN_TEST_SND: i32 = 2011;
const IDC_BTN_SAVE: i32 = 2012;
const IDC_BTN_CANCEL: i32 = 2013;
const IDC_SL_PER_MIN: i32 = 2014;
const IDC_RP_PER_MIN: i32 = 2015;
const IDC_BOMB_COUNT: i32 = 2016;
const IDC_BOMB_KEY: i32 = 2017;
const IDC_CHK_BOMB: i32 = 2018;
const IDC_BASE_COUNT: i32 = 2019;
const IDC_MATCH_BR: i32 = 2020;
const IDC_CHK_MAP_HOLD_LIVE: i32 = 2022;
const IDC_MANUAL_TIMER: i32 = 2023;
const IDC_BTN_SET_TIMER: i32 = 2024;
const IDC_MANUAL_BASE: i32 = 2025;
const IDC_MANUAL_TOTAL: i32 = 2026;
const IDC_BTN_SET_PTS: i32 = 2027;
const IDC_LANGUAGE: i32 = 2028;

// Hotkey edit box IDs
const IDC_HK_SCORE: i32 = 2101;
const IDC_HK_RESET: i32 = 2102;
const IDC_HK_BASE0: i32 = 2103;
const IDC_HK_EXIT: i32 = 2104;
const IDC_HK_MAP: i32 = 2105;
const IDC_HK_MAP_TOG: i32 = 2106;
const IDC_HK_ERA: i32 = 2107;
const IDC_HK_SZ_CYCLE: i32 = 2108;
const IDC_HK_OP_CYCLE: i32 = 2109;
const IDC_HK_ZOOM_CYCLE: i32 = 2110;
const IDC_HK_BOMB_TRIG: i32 = 2112;
const IDC_HK_BOMB_TOG: i32 = 2113;
const IDC_HK_MAP_PAUSE: i32 = 2114;
const IDC_HK_RESET_PTS: i32 = 2115;

// Event era multipliers (from War Thunder table: BS = x2.3)
const ERAS: &[(&str, f64)] = &[
    ("I-IV", 0.9),
    ("V", 1.0),
    ("VI", 1.1),
    ("VII-IX", 1.2),
];

// Orange/gold scoreboard highlight (HSV: H 0..180, S/V 0..255)
const ORANGE_H_LOW: u8 = 12;
const ORANGE_H_HIGH: u8 = 32;
const ORANGE_S_LOW: u8 = 65;
const ORANGE_V_LOW: u8 = 105;

const SB_Y_MIN: f32 = 0.22;
const SB_Y_MAX: f32 = 0.88;
const SCORE_COL_LEFT_X1: f32 = 0.175;
const SCORE_COL_LEFT_X2: f32 = 0.228;
const SCORE_COL_HALF_H: f32 = 0.0135;

// Overlay (flush bottom-right, Arial 14 Bold matching timer.ahk + Event/SL + Plane/Bombs lines above)
const OVERLAY_W: i32 = 520;
const OVERLAY_H: i32 = 72;
const TRANS_COLORREF: COLORREF = COLORREF(0x00010101); // BGR #010101

const DEATH_KEYWORDS: &[&str] = &[
    "rozbił się",
    "rozbila się",
    "crashed",
    "wysiadł",
    "bailed",
    "zniszczony",
    "destroyed",
];
const KILL_KEYWORDS: &[&str] = &["zestrzelił", "shot down", "zniszczył", "destroyed"];

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

fn default_target_points() -> i32 {
    DEFAULT_TARGET_POINTS
}
fn default_event_mode_mult() -> f64 {
    DEFAULT_EVENT_MODE_MULT
}
fn default_event_rank() -> String {
    "I-IV".to_string()
}
fn default_true() -> bool {
    true
}
fn default_sound_path() -> String {
    "embedded".to_string()
}
fn default_minimap_size() -> i32 {
    DEFAULT_MINIMAP_SIZE
}
fn default_minimap_opacity() -> u8 {
    DEFAULT_MINIMAP_OPACITY
}
fn default_map_crop() -> [f32; 4] {
    DEFAULT_MAP_CROP
}
fn default_hk_score() -> String { "Tab".to_string() }
fn default_hk_reset() -> String { "Delete".to_string() }
fn default_hk_base0() -> String { "Shift+Delete".to_string() }
fn default_hk_exit() -> String { "Alt+Delete".to_string() }
fn default_hk_map() -> String { "M".to_string() }
fn default_hk_map_tog() -> String { "Insert".to_string() }
fn default_hk_era() -> String { "End".to_string() }
fn default_hk_sz_cycle() -> String { "PgUp".to_string() }
fn default_hk_op_cycle() -> String { "PgDn".to_string() }
fn default_hk_zoom_cycle() -> String { "Home".to_string() }
fn default_minimap_zoom() -> i32 { 100 }
fn default_hk_bomb_trig() -> String { "NumpadEnter".to_string() }
fn default_hk_bomb_tog() -> String { "NumpadAdd".to_string() }
fn default_hk_map_pause() -> String { "Pause".to_string() }
fn default_hk_reset_pts() -> String { "F9".to_string() }
fn default_bomb_count() -> i32 { 6 }
fn default_bomb_hold_ms() -> u64 { 8 }
fn default_bomb_delay_ms() -> u64 { 15 }
fn default_bomb_cooldown_ms() -> u64 { 4000 }
fn default_bomb_key() -> String { "Space".to_string() }
fn default_base_count() -> i32 { 4 }

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Hotkeys {
    #[serde(default = "default_hk_score")]
    score: String,
    #[serde(default = "default_hk_reset")]
    reset: String,
    #[serde(default = "default_hk_base0")]
    base_zero: String,
    #[serde(default = "default_hk_exit")]
    exit: String,
    #[serde(default = "default_hk_map")]
    capture_map: String,
    #[serde(default = "default_hk_map_tog")]
    toggle_map: String,
    #[serde(default = "default_hk_era")]
    cycle_era: String,
    #[serde(default = "default_hk_sz_cycle")]
    cycle_map_size: String,
    #[serde(default = "default_hk_op_cycle")]
    cycle_map_opacity: String,
    #[serde(default = "default_hk_zoom_cycle")]
    cycle_map_zoom: String,
    #[serde(default = "default_hk_bomb_trig")]
    bomb_trigger: String,
    #[serde(default = "default_hk_bomb_tog")]
    bomb_toggle: String,
    #[serde(default = "default_hk_map_pause")]
    pause_map: String,
    #[serde(default = "default_hk_reset_pts")]
    reset_score: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            score: default_hk_score(),
            reset: default_hk_reset(),
            base_zero: default_hk_base0(),
            exit: default_hk_exit(),
            capture_map: default_hk_map(),
            toggle_map: default_hk_map_tog(),
            cycle_era: default_hk_era(),
            cycle_map_size: default_hk_sz_cycle(),
            cycle_map_opacity: default_hk_op_cycle(),
            cycle_map_zoom: default_hk_zoom_cycle(),
            bomb_trigger: default_hk_bomb_trig(),
            bomb_toggle: default_hk_bomb_tog(),
            pause_map: default_hk_map_pause(),
            reset_score: default_hk_reset_pts(),
        }
    }
}

const VK_NUMPAD_ENTER: i32 = 0x10D;
static NUMPAD_ENTER_DOWN: AtomicBool = AtomicBool::new(false);
static MAIN_ENTER_DOWN: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn kb_hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        let info = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if info.vkCode == 0x0D {
            let is_down = wp.0 as u32 == WM_KEYDOWN || wp.0 as u32 == WM_SYSKEYDOWN;
            let is_up = wp.0 as u32 == WM_KEYUP || wp.0 as u32 == WM_SYSKEYUP;
            let extended = (info.flags.0 & 1) != 0; // LLKHF_EXTENDED
            if is_down {
                if extended {
                    NUMPAD_ENTER_DOWN.store(true, Ordering::Relaxed);
                } else {
                    MAIN_ENTER_DOWN.store(true, Ordering::Relaxed);
                }
            } else if is_up {
                if extended {
                    NUMPAD_ENTER_DOWN.store(false, Ordering::Relaxed);
                } else {
                    MAIN_ENTER_DOWN.store(false, Ordering::Relaxed);
                }
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
#[derive(Debug, Clone, Copy)]
struct HotkeySpec {
    ctrl: bool,
    shift: bool,
    alt: bool,
    vk: i32,
}

fn parse_hotkey(s: &str) -> Option<HotkeySpec> {
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut vk: Option<i32> = None;

    for raw in s.split('+') {
        let tok = raw.trim().to_ascii_lowercase();
        if tok.is_empty() {
            continue;
        }
        match tok.as_str() {
            "ctrl" | "control" => ctrl = true,
            "shift" => shift = true,
            "alt" | "menu" => alt = true,
            "tab" => vk = Some(VK_TAB.0 as i32),
            "del" | "delete" => vk = Some(VK_DELETE.0 as i32),
            "ins" | "insert" => vk = Some(VK_INSERT.0 as i32),
            "home" => vk = Some(0x24),
            "end" => vk = Some(VK_END.0 as i32),
            "pgup" | "pageup" | "prior" => vk = Some(VK_PRIOR.0 as i32),
            "pgdn" | "pagedown" | "next" => vk = Some(VK_NEXT.0 as i32),
            "space" => vk = Some(0x20),
            "numpadenter" | "numenter" => vk = Some(VK_NUMPAD_ENTER),
            "enter" | "return" => vk = Some(0x0D),
            "esc" | "escape" => vk = Some(0x1B),
            "backspace" | "bksp" => vk = Some(0x08),
            "up" => vk = Some(0x26),
            "down" => vk = Some(0x28),
            "left" => vk = Some(0x25),
            "right" => vk = Some(0x27),
            "pause" => vk = Some(0x13),
            "scrolllock" => vk = Some(0x91),
            "capslock" | "caps" => vk = Some(0x14),
            "numlock" => vk = Some(0x90),
            "numpadadd" | "numadd" | "add" | "numpad+" | "num+" => vk = Some(0x6B),
            "numpadsub" | "numsub" | "sub" | "subtract" | "numpad-" | "num-" => vk = Some(0x6D),
            "numpadmult" | "nummult" | "mult" | "multiply" | "numpad*" | "num*" => vk = Some(0x6A),
            "numpaddiv" | "numdiv" | "div" | "divide" | "numpad/" | "num/" => vk = Some(0x6F),
            "-" | "minus" => vk = Some(0xBD),
            "=" | "equals" | "plus" => vk = Some(0xBB),
            "," | "comma" => vk = Some(0xBC),
            "." | "period" => vk = Some(0xBE),
            ";" | "semicolon" => vk = Some(0xBA),
            "'" | "quote" => vk = Some(0xDE),
            "/" | "slash" => vk = Some(0xBF),
            "\\" | "backslash" => vk = Some(0xDC),
            "[" | "lbracket" => vk = Some(0xDB),
            "]" | "rbracket" => vk = Some(0xDD),
            "`" | "tilde" | "grave" => vk = Some(0xC0),
            t if t.starts_with('f') && t.len() >= 2 => {
                if let Ok(n) = t[1..].parse::<i32>() {
                    if (1..=12).contains(&n) {
                        vk = Some(0x6F + n);
                    }
                }
            }
            t if t.starts_with("num") && t.len() >= 4 => {
                let d = t.trim_start_matches("numpad").trim_start_matches("num");
                if let Ok(n) = d.parse::<i32>() {
                    if (0..=9).contains(&n) {
                        vk = Some(0x60 + n);
                    }
                }
            }
            t if t.len() == 1 => {
                let ch = t.as_bytes()[0];
                if ch.is_ascii_lowercase() {
                    vk = Some((ch - b'a' + b'A') as i32);
                } else if ch.is_ascii_digit() {
                    vk = Some(ch as i32);
                }
            }
            _ => return None,
        }
    }

    // Support standalone modifier bindings ("Shift", "Ctrl", "Alt")
    if vk.is_none() {
        let low = s.trim().to_ascii_lowercase();
        if low == "shift" {
            return Some(HotkeySpec { ctrl: false, shift: false, alt: false, vk: VK_SHIFT.0 as i32 });
        } else if low == "ctrl" || low == "control" {
            return Some(HotkeySpec { ctrl: false, shift: false, alt: false, vk: VK_CONTROL.0 as i32 });
        } else if low == "alt" || low == "menu" {
            return Some(HotkeySpec { ctrl: false, shift: false, alt: false, vk: VK_MENU.0 as i32 });
        }
    }

    vk.map(|v| HotkeySpec { ctrl, shift, alt, vk: v })
}

unsafe fn is_hotkey_down(spec: Option<HotkeySpec>, ctrl: bool, shift: bool, alt: bool) -> bool {
    let Some(sp) = spec else {
        return false;
    };
    if sp.vk == VK_SHIFT.0 as i32 {
        return shift && !ctrl && !alt;
    }
    if sp.vk == VK_CONTROL.0 as i32 {
        return ctrl && !shift && !alt;
    }
    if sp.vk == VK_MENU.0 as i32 {
        return alt && !ctrl && !shift;
    }
    if sp.ctrl != ctrl || sp.shift != shift || sp.alt != alt {
        return false;
    }
    if sp.vk == VK_NUMPAD_ENTER {
        return NUMPAD_ENTER_DOWN.load(Ordering::Relaxed);
    }
    if sp.vk == 0x0D {
        return MAIN_ENTER_DOWN.load(Ordering::Relaxed);
    }
    (GetAsyncKeyState(sp.vk) as u16 & 0x8000) != 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    nick: String,
    #[serde(default = "default_target_points")]
    target_points: i32,
    #[serde(default = "default_event_mode_mult")]
    event_mode_mult: f64,
    #[serde(default = "default_event_rank")]
    event_rank: String,
    #[serde(default = "default_true")]
    show_event_points: bool,
    #[serde(default = "default_true")]
    sound_enabled: bool,
    #[serde(default = "default_sound_path")]
    sound_path: String,
    #[serde(default = "default_true")]
    minimap_enabled: bool,
    #[serde(default = "default_minimap_size")]
    minimap_size: i32,
    #[serde(default = "default_minimap_opacity")]
    minimap_opacity: u8,
    #[serde(default = "default_minimap_zoom")]
    minimap_zoom: i32,
    #[serde(default = "default_map_crop")]
    map_crop: [f32; 4],
    #[serde(default = "default_true")]
    log_cycles: bool,
    #[serde(default)]
    sl_per_min: i32,
    #[serde(default)]
    rp_per_min: i32,
    #[serde(default = "default_true")]
    show_plane_info: bool,
    #[serde(default)]
    bomb_enabled: bool,
    #[serde(default = "default_bomb_count")]
    bomb_count: i32,
    #[serde(default = "default_bomb_hold_ms")]
    bomb_hold_ms: u64,
    #[serde(default = "default_bomb_delay_ms")]
    bomb_delay_ms: u64,
    #[serde(default = "default_bomb_cooldown_ms")]
    bomb_cooldown_ms: u64,
    #[serde(default = "default_bomb_key")]
    bomb_key: String,
    #[serde(default = "default_base_count")]
    base_count: i32,
    #[serde(default)]
    match_br_override: f32,
    #[serde(default)]
    minimap_paused: bool,
    #[serde(default)]
    minimap_hold_live: bool,
    #[serde(default = "default_language")]
    language: String,
    #[serde(default)]
    hotkeys: Hotkeys,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            nick: String::new(),
            target_points: default_target_points(),
            event_mode_mult: default_event_mode_mult(),
            event_rank: default_event_rank(),
            show_event_points: true,
            sound_enabled: true,
            sound_path: default_sound_path(),
            minimap_enabled: true,
            minimap_size: default_minimap_size(),
            minimap_opacity: default_minimap_opacity(),
            minimap_zoom: default_minimap_zoom(),
            map_crop: default_map_crop(),
            log_cycles: true,
            sl_per_min: 0,
            rp_per_min: 0,
            show_plane_info: true,
            bomb_enabled: false,
            bomb_count: default_bomb_count(),
            bomb_hold_ms: default_bomb_hold_ms(),
            bomb_delay_ms: default_bomb_delay_ms(),
            bomb_cooldown_ms: default_bomb_cooldown_ms(),
            bomb_key: default_bomb_key(),
            base_count: default_base_count(),
            match_br_override: 0.0,
            minimap_paused: false,
            minimap_hold_live: false,
            language: default_language(),
            hotkeys: Hotkeys::default(),
        }
    }
}

static BOMB_BUSY: AtomicBool = AtomicBool::new(false);

fn trigger_bomb_drop(cfg: &Config) {
    let count = cfg.bomb_count;
    if count <= 0 {
        return;
    }
    let Some(spec) = parse_hotkey(&cfg.bomb_key) else {
        println!("[BOMB] Invalid bomb_key: {:?}", cfg.bomb_key);
        return;
    };
    if BOMB_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let vk = spec.vk as u16;
    let hold_ms = cfg.bomb_hold_ms.clamp(1, 200);
    let delay_ms = cfg.bomb_delay_ms.clamp(1, 500);
    let cooldown_ms = cfg.bomb_cooldown_ms.min(30_000);
    let key_name = cfg.bomb_key.clone();
    thread::spawn(move || {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        println!(
            "[BOMB] Dropping x{} ({}, vk=0x{:X}, scan=0x{:X}, hold={}ms, delay={}ms)",
            count, key_name, vk, scan, hold_ms, delay_ms
        );
        for _ in 0..count {
            unsafe {
                let down = INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(vk),
                            wScan: scan,
                            dwFlags: if scan != 0 { KEYEVENTF_SCANCODE } else { Default::default() },
                            ..Default::default()
                        },
                    },
                };
                SendInput(&[down], std::mem::size_of::<INPUT>() as i32);
            }
            thread::sleep(Duration::from_millis(hold_ms));
            unsafe {
                let up = INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(vk),
                            wScan: scan,
                            dwFlags: if scan != 0 {
                                KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP
                            } else {
                                KEYEVENTF_KEYUP
                            },
                            ..Default::default()
                        },
                    },
                };
                SendInput(&[up], std::mem::size_of::<INPUT>() as i32);
            }
            thread::sleep(Duration::from_millis(delay_ms));
        }
        if cooldown_ms > 0 {
            thread::sleep(Duration::from_millis(cooldown_ms));
        }
        BOMB_BUSY.store(false, Ordering::SeqCst);
        println!("[BOMB] Ready");
    });
}

/// Empirical SB EC Useful Actions % reward curve for planes (capped at 92% at 1050+ pts).
/// Derived from community dataset (126 measurements):
/// 200=54%, 300=67%, 400=76%, 500=82%, 600=86%, 800=90%, 900=91%, 1050+=92%.
fn reward_pct_planes(points: i32) -> i32 {
    if points <= 0 {
        return 0;
    }
    const TABLE: &[(f32, f32)] = &[
        (0.0, 0.0),
        (135.0, 41.0),
        (200.0, 54.0),
        (215.0, 56.0),
        (274.0, 64.0),
        (300.0, 67.0),
        (313.0, 69.0),
        (366.0, 74.0),
        (394.0, 76.0),
        (432.0, 78.0),
        (447.0, 79.0),
        (477.0, 81.0),
        (500.0, 82.0),
        (519.0, 83.0),
        (567.0, 85.0),
        (600.0, 86.0),
        (647.0, 87.0),
        (711.0, 88.0),
        (750.0, 89.0),
        (800.0, 90.0),
        (900.0, 91.0),
        (1050.0, 92.0),
    ];
    let p = points as f32;
    if p >= 1050.0 {
        return 92;
    }
    for win in TABLE.windows(2) {
        let (x0, y0) = win[0];
        let (x1, y1) = win[1];
        if p >= x0 && p <= x1 {
            let t = (p - x0) / (x1 - x0);
            return (y0 + t * (y1 - y0)).round() as i32;
        }
    }
    92
}

fn format_compact(val: i32) -> String {
    if val >= 1000 {
        format!("{:.1}k", val as f32 / 1000.0)
    } else {
        val.to_string()
    }
}

// ---------------------------------------------------------------------------
// Embedded Aircraft & Bombing Database (684 aircraft from wt-bombing-calculator)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct AircraftInfo {
    name: String,
    rank: u8,
    sb_br: f32,
    vtype: String,
    bombs_per_base: String,
    tnt_kg: i32,
    all_options: String,
}

fn db_file_path() -> PathBuf {
    app_dir().join("aircraft_db.tsv")
}

fn db_sha_path() -> PathBuf {
    app_dir().join("aircraft_db_sha.txt")
}

fn curl_get_text(url: &str, timeout_secs: u32) -> Option<String> {
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args([
        "-fsSL",
        "--max-time",
        &timeout_secs.to_string(),
        "-H",
        "User-Agent: wt-sim-buddy",
        url,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn base_hp_for_sb_br(br: f32) -> u64 {
    for (mx, hp) in [
        (2.0, 4000u64),
        (3.3, 6000),
        (4.7, 10000),
        (6.3, 16000),
        (7.7, 22000),
    ] {
        if br <= mx {
            return hp;
        }
    }
    25900
}

fn effective_base_hp(br: f32, base_count: i32) -> u64 {
    if base_count == 3 {
        if br <= 2.0 {
            6000
        } else if br <= 3.3 {
            8000
        } else if br <= 4.7 {
            10000
        } else {
            12000
        }
    } else {
        base_hp_for_sb_br(br)
    }
}

fn rebuild_aircraft_db_from_remote(sha: &str) -> Result<usize, String> {
    let base = "https://raw.githubusercontent.com/pablitoessasito/wt-bombing-calculator/main/src/data";
    let ac_txt = curl_get_text(&format!("{base}/aircraft.json"), 20).ok_or("aircraft.json failed")?;
    let br_txt = curl_get_text(&format!("{base}/battle-ratings.json"), 20).ok_or("battle-ratings.json failed")?;
    let vt_txt = curl_get_text(&format!("{base}/vehicle-types.json"), 20).ok_or("vehicle-types.json failed")?;
    let bm_txt = curl_get_text(&format!("{base}/bombs.json"), 20).ok_or("bombs.json failed")?;

    let ac: Vec<serde_json::Value> = serde_json::from_str(&ac_txt).map_err(|e| e.to_string())?;
    let brs: serde_json::Value = serde_json::from_str(&br_txt).map_err(|e| e.to_string())?;
    let vts: serde_json::Value = serde_json::from_str(&vt_txt).map_err(|e| e.to_string())?;
    let bms: Vec<serde_json::Value> = serde_json::from_str(&bm_txt).map_err(|e| e.to_string())?;

    let mut bomb_map = std::collections::HashMap::<String, (String, f64)>::new();
    for b in &bms {
        if let Some(id) = b.get("id").and_then(|x| x.as_str()) {
            let nm = b
                .get("chartName")
                .and_then(|x| x.as_str())
                .unwrap_or(id)
                .to_string();
            let tnt = b.get("tntKg").and_then(|x| x.as_f64()).unwrap_or(0.0);
            bomb_map.insert(id.to_string(), (nm, tnt));
        }
    }

    let mut lines = Vec::with_capacity(ac.len());
    for a in &ac {
        let Some(aid) = a.get("id").and_then(|x| x.as_str()) else {
            continue;
        };
        let name = a
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or(aid)
            .replace('\t', " ");
        let rank = a.get("rank").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
        let sb_br = brs
            .get(aid)
            .and_then(|x| x.get("air"))
            .and_then(|arr| arr.get(2))
            .and_then(|v| v.as_f64())
            .or_else(|| a.get("br").and_then(|v| v.as_f64()))
            .unwrap_or(1.0) as f32;
        let vtype = vts
            .get(aid)
            .and_then(|x| x.as_str())
            .unwrap_or("fighter");
        let target_hp = base_hp_for_sb_br(sb_br);

        let mut seen = Vec::<String>::new();
        let mut best_summary = String::new();
        let mut best_tnt = 0i32;

        if let Some(opts) = a.get("options").and_then(|x| x.as_array()) {
            for opt in opts {
                if opt.get("discouraged").and_then(|x| x.as_bool()).unwrap_or(false) {
                    continue;
                }
                let Some(scheds) = opt.get("schedules").and_then(|x| x.as_array()) else {
                    continue;
                };
                let chosen = scheds
                    .iter()
                    .find(|sc| sc.get("baseHp").and_then(|h| h.as_u64()) == Some(target_hp) && sc.get("bases").is_some())
                    .or_else(|| scheds.first());
                let Some(items) = chosen
                    .and_then(|sc| sc.get("bases"))
                    .and_then(|bs| bs.get(0))
                    .and_then(|b0| b0.get("items"))
                    .and_then(|it| it.as_array())
                else {
                    continue;
                };
                if items.is_empty() {
                    continue;
                }
                let mut parts = Vec::new();
                let mut total_tnt = 0.0f64;
                for it in items {
                    let bid = it.get("bombId").and_then(|x| x.as_str()).unwrap_or("");
                    let cnt = it.get("count").and_then(|x| x.as_u64()).unwrap_or(0);
                    let (nm, tnt) = bomb_map
                        .get(bid)
                        .cloned()
                        .unwrap_or_else(|| (bid.to_string(), 0.0));
                    parts.push(format!("{cnt}x{nm}"));
                    total_tnt += (cnt as f64) * tnt;
                }
                let s = parts.join("+");
                let tnt_i = total_tnt.round() as i32;
                if best_summary.is_empty() {
                    best_summary = s.clone();
                    best_tnt = tnt_i;
                }
                let entry = if tnt_i > 0 {
                    format!("{s} ({tnt_i}kg)")
                } else {
                    s
                };
                if !seen.contains(&entry) {
                    seen.push(entry);
                }
                if seen.len() >= 3 {
                    break;
                }
            }
        }
        let all_opts = seen.join(" | ");
        lines.push(format!(
            "{aid}\t{name}\t{rank}\t{sb_br}\t{vtype}\t{best_summary}\t{best_tnt}\t{all_opts}"
        ));
    }

    let content = lines.join("\n") + "\n";
    std::fs::write(db_file_path(), content).map_err(|e| e.to_string())?;
    std::fs::write(db_sha_path(), sha).map_err(|e| e.to_string())?;
    Ok(lines.len())
}

fn spawn_db_update_check() {
    thread::spawn(|| {
        let api_url = "https://api.github.com/repos/pablitoessasito/wt-bombing-calculator/commits?path=src/data&per_page=1";
        let Some(body) = curl_get_text(api_url, 8) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
            return;
        };
        let Some(remote_sha) = v
            .get(0)
            .and_then(|c| c.get("sha"))
            .and_then(|s| s.as_str())
        else {
            return;
        };
        let local_sha = std::fs::read_to_string(db_sha_path())
            .unwrap_or_default()
            .trim()
            .to_string();
        if local_sha == remote_sha && db_file_path().exists() {
            println!("[DB] Bombing data up to date ({})", &remote_sha[..remote_sha.len().min(7)]);
            return;
        }
        println!(
            "[DB] New bombing data detected ({}) -> updating...",
            &remote_sha[..remote_sha.len().min(7)]
        );
        match rebuild_aircraft_db_from_remote(remote_sha) {
            Ok(cnt) => println!("[DB] Updated {cnt} aircraft (with TNT & presets)"),
            Err(e) => println!("[DB] Update skipped: {e}"),
        }
    });
}

fn rank_to_event_era(rank: u8) -> &'static str {
    match rank {
        1..=4 => "I-IV",
        5 => "V",
        6 => "VI",
        _ => "VII-IX",
    }
}

fn normalize_plane_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn parse_aircraft_row(line: &str) -> Option<(String, String, AircraftInfo)> {
    let mut cols = line.split('\t');
    let id = cols.next()?;
    let name = cols.next()?;
    let rank: u8 = cols.next()?.parse().ok()?;
    let sb_br: f32 = cols.next()?.parse().ok()?;
    let vtype = cols.next().unwrap_or("fighter");
    let bombs_per_base = cols.next().unwrap_or("").trim();
    let tnt_kg: i32 = cols.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let all_options = cols.next().unwrap_or("").trim();
    let id_short = id.split_once('-').map(|(_, r)| r).unwrap_or(id);
    Some((
        normalize_plane_key(name),
        normalize_plane_key(id_short),
        AircraftInfo {
            name: name.to_string(),
            rank,
            sb_br,
            vtype: vtype.to_string(),
            bombs_per_base: bombs_per_base.to_string(),
            tnt_kg,
            all_options: all_options.to_string(),
        },
    ))
}

fn lookup_aircraft(query: &str) -> Option<AircraftInfo> {
    let q = normalize_plane_key(query);
    if q.len() < 2 {
        return None;
    }
    let ext_db = std::fs::read_to_string(db_file_path()).ok();
    let source = ext_db.as_deref().unwrap_or(EMBEDDED_AIRCRAFT_DB);
    let mut fuzzy: Option<AircraftInfo> = None;
    for line in source.lines() {
        let Some((name_k, id_k, info)) = parse_aircraft_row(line) else {
            continue;
        };
        if q == name_k || q == id_k {
            return Some(info);
        }
        if fuzzy.is_none()
            && q.len() >= 3
            && (name_k.starts_with(&q)
                || q.starts_with(&name_k) && name_k.len() >= 3
                || id_k.starts_with(&q)
                || q.starts_with(&id_k) && id_k.len() >= 3)
        {
            fuzzy = Some(info);
        }
    }
    fuzzy
}

fn extract_plane_from_hudmsg(msg: &str, nick_lower: &str) -> Option<String> {
    if nick_lower.is_empty() {
        return None;
    }
    let ml = msg.to_lowercase();
    let pos = ml.find(nick_lower)?;
    let rest = &msg[pos + nick_lower.len()..];
    let rest_trim = rest.trim_start();
    if !rest_trim.starts_with('(') {
        return None;
    }
    let inner = &rest_trim[1..];
    // Handle nested parens like "ITP (M-1)"
    let mut depth = 1i32;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let candidate = inner[..idx].trim();
                    if !candidate.is_empty() && candidate.len() <= 40 {
                        return Some(candidate.to_string());
                    }
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn config_path() -> PathBuf {
    app_dir().join("wt_sim_tracker_config.json")
}

fn csv_path() -> PathBuf {
    app_dir().join("wt_sim_cycles.csv")
}

fn save_config(cfg: &Config) {
    let _ = std::fs::write(config_path(), serde_json::to_string_pretty(cfg).unwrap_or_default());
}

fn era_multiplier(rank: &str) -> f64 {
    let norm = rank.trim().to_uppercase().replace('–', "-");
    for (name, mult) in ERAS {
        if *name == norm {
            return *mult;
        }
    }
    0.9
}

fn era_index(rank: &str) -> usize {
    let norm = rank.trim().to_uppercase().replace('–', "-");
    ERAS.iter().position(|(n, _)| *n == norm).unwrap_or(0)
}

fn next_era(rank: &str) -> &'static str {
    ERAS[(era_index(rank) + 1) % ERAS.len()].0
}

fn load_or_prompt_config(cli_nick: Option<String>) -> Config {
    let mut cfg: Config = std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let mut dirty = false;
    if let Some(n) = cli_nick {
        let trimmed = n.trim().to_string();
        if !trimmed.is_empty() {
            cfg.nick = trimmed;
            dirty = true;
        }
    }

    if cfg.nick.trim().is_empty() {
        println!("\n=== Pierwsze uruchomienie ===");
        println!("Podaj swoj dokladny nick w War Thunder (do wykrywania smierci w /hudmsg):");
        print!("Nick w grze: ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
        cfg.nick = if line.trim().is_empty() {
            DEFAULT_NICK.to_string()
        } else {
            line.trim().to_string()
        };
        dirty = true;
    }

    cfg.target_points = cfg.target_points.max(1);
    cfg.minimap_size = cfg.minimap_size.clamp(140, 720);
    cfg.minimap_opacity = cfg.minimap_opacity.clamp(40, 255);

    if dirty || !config_path().exists() {
        save_config(&cfg);
    }
    println!(
        "[CFG] nick={} | target={} | era={} (x{:.1}) | BS=x{:.1} | minimap={}px ({}%) | sound={} ({})",
        cfg.nick,
        cfg.target_points,
        cfg.event_rank,
        era_multiplier(&cfg.event_rank),
        cfg.event_mode_mult,
        cfg.minimap_size,
        (cfg.minimap_opacity as f32 / 255.0 * 100.0).round() as u32,
        if cfg.sound_enabled { "ON" } else { "OFF" },
        if cfg.sound_path.is_empty() || cfg.sound_path == "embedded" || !Path::new(&cfg.sound_path).exists() {
            "embedded MP3"
        } else {
            "custom file"
        }
    );
    cfg
}

// ---------------------------------------------------------------------------
// Embedded + Custom Native Sound Alerts (Win32 MCI for MP3/WAV + Beep fallback)
// ---------------------------------------------------------------------------

fn resolve_sound_file(cfg_path: &str) -> PathBuf {
    let trimmed = cfg_path.trim();
    if !trimmed.is_empty() && trimmed != "embedded" && Path::new(trimmed).exists() {
        return PathBuf::from(trimmed);
    }
    let tmp = std::env::temp_dir().join("wt_sim_tracker_alert.mp3");
    let need_write = std::fs::metadata(&tmp)
        .map(|m| m.len() != EMBEDDED_SOUND.len() as u64)
        .unwrap_or(true);
    if need_write {
        let _ = std::fs::write(&tmp, EMBEDDED_SOUND);
    }
    tmp
}

fn play_alert_sound(cfg: &Config, fallback_freq: u32, force: bool) {
    if !force && !cfg.sound_enabled {
        return;
    }
    let cfg_path = cfg.sound_path.clone();
    thread::spawn(move || {
        let target = resolve_sound_file(&cfg_path);
        if target.exists() {
            let escaped = target.to_string_lossy().replace('"', "");
            let close_cmd: Vec<u16> = "close wt_sim_snd\0".encode_utf16().collect();
            let open_cmd: Vec<u16> = format!("open \"{}\" type mpegvideo alias wt_sim_snd\0", escaped)
                .encode_utf16()
                .collect();
            let play_cmd: Vec<u16> = "play wt_sim_snd from 0 wait\0".encode_utf16().collect();
            unsafe {
                mciSendStringW(close_cmd.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut());
                let rc = mciSendStringW(
                    open_cmd.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                );
                if rc == 0 {
                    mciSendStringW(
                        play_cmd.as_ptr(),
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                    );
                    mciSendStringW(
                        close_cmd.as_ptr(),
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                    );
                    return;
                }
            }
        }
        unsafe {
            Beep(fallback_freq, 200);
        }
    });
}

// ---------------------------------------------------------------------------
// Cycle CSV Logger
// ---------------------------------------------------------------------------

fn log_cycle_csv(
    cfg: &Config,
    earned_pts: i32,
    total_pts: i32,
    duration_sec: f64,
    reason: &str,
) {
    if !cfg.log_cycles {
        return;
    }
    let path = csv_path();
    let write_header = !path.exists();
    let mult = cfg.event_mode_mult * era_multiplier(&cfg.event_rank);
    let ev_cycle = (earned_pts as f64 * mult).round() as i32;
    let ev_total = (total_pts as f64 * mult).round() as i32;
    let pct = reward_pct_planes(earned_pts);
    let est_sl = ((cfg.sl_per_min as f64) * 15.0 * (pct as f64 / 100.0)).round() as i32;
    let est_rp = ((cfg.rp_per_min as f64) * 15.0 * (pct as f64 / 100.0)).round() as i32;

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        if write_header {
            let _ = writeln!(
                file,
                "timestamp,nick,era,earned_pts,target_pts,total_pts,event_pts_cycle,event_pts_total,duration_sec,reason,reward_pct,est_sl_landing,est_rp_landing"
            );
        }
        let _ = writeln!(
            file,
            "{},{},{},{},{},{},{},{},{:.0},{},{},{},{}",
            local_timestamp(),
            cfg.nick,
            cfg.event_rank,
            earned_pts,
            cfg.target_points,
            total_pts,
            ev_cycle,
            ev_total,
            duration_sec.max(0.0),
            reason,
            pct,
            est_sl,
            est_rp
        );
    }
}

// ---------------------------------------------------------------------------
// Shared Tracker State
// ---------------------------------------------------------------------------

struct TrackerState {
    cfg: Config,
    timer_running: bool,
    cycle_start: Option<Instant>,
    total_score: Option<i32>,
    baseline_score: Option<i32>,
    api_connected: bool,
    in_flight: bool,
    status_flash: String,
    status_flash_until: Option<Instant>,
    alert_600_sent: bool,
    alert_2m_sent: bool,
    alert_30s_sent: bool,
    minimap_src: Option<BgraImage>,
    minimap_prev_src: Option<BgraImage>,
    minimap_version: u64,
    detected_aircraft: Option<AircraftInfo>,
    detected_plane_raw: Option<String>,
    detected_plane_from_ind: bool,
    running: bool,
}

impl TrackerState {
    fn new(cfg: Config) -> Self {
        Self {
            cfg,
            timer_running: false,
            cycle_start: None,
            total_score: None,
            baseline_score: None,
            api_connected: false,
            in_flight: false,
            status_flash: String::new(),
            status_flash_until: None,
            alert_600_sent: false,
            alert_2m_sent: false,
            alert_30s_sent: false,
            minimap_src: None,
            minimap_prev_src: None,
            minimap_version: 0,
            detected_aircraft: None,
            detected_plane_raw: None,
            detected_plane_from_ind: false,
            running: true,
        }
    }

    fn apply_detected_plane(&mut self, raw: &str, source: &str) {
        let trimmed = raw.trim();
        if trimmed.len() < 2 || trimmed.eq_ignore_ascii_case("dummy_plane") {
            return;
        }
        // /indicators gives the exact internal variant (e.g. a_10a_late = Rank 7).
        // Do not let shorter display names from TAB/HUD (e.g. "A-10A" = Rank 6) overwrite it.
        if source != "IND" && self.detected_plane_from_ind {
            return;
        }
        let changed = self
            .detected_plane_raw
            .as_deref()
            .map(|p| normalize_plane_key(p) != normalize_plane_key(trimmed))
            .unwrap_or(true);
        if !changed {
            return;
        }
        self.detected_plane_raw = Some(trimmed.to_string());
        if source == "IND" {
            self.detected_plane_from_ind = true;
        }
        if let Some(info) = lookup_aircraft(trimmed) {
            let era = rank_to_event_era(info.rank);
            if self.cfg.event_rank != era {
                self.cfg.event_rank = era.to_string();
                save_config(&self.cfg);
            }
            let bomb_txt = if !info.all_options.is_empty() {
                info.all_options.as_str()
            } else if !info.bombs_per_base.is_empty() {
                info.bombs_per_base.as_str()
            } else {
                "brak danych bomb"
            };
            println!(
                "[PLANE:{source}] {} | Rank {} ({}) | SB BR {:.1} | {} | Baza: {}",
                info.name, info.rank, era, info.sb_br, info.vtype, bomb_txt
            );
            self.detected_aircraft = Some(info);
        } else {
            println!("[PLANE:{source}] {} (nie znaleziono w bazie bomb)", trimmed);
            self.detected_aircraft = None;
        }
    }

    fn plane_line(&self) -> Option<String> {
        let mut base = if self.cfg.show_plane_info {
            if let Some(ref info) = self.detected_aircraft {
                let br = if self.cfg.match_br_override > 0.0 {
                    self.cfg.match_br_override
                } else {
                    info.sb_br
                };
                let bcount = if self.cfg.base_count == 3 { 3 } else { 4 };
                let hp = effective_base_hp(br, bcount);
                let hp_k = if hp % 1000 == 0 {
                    format!("{}k", hp / 1000)
                } else {
                    format!("{:.1}k", hp as f32 / 1000.0)
                };
                if info.bombs_per_base.is_empty() {
                    Some(format!("{} [{:.1} | {}B {}]", info.name, br, bcount, hp_k))
                } else if info.tnt_kg > 0 {
                    Some(format!(
                        "{} [{:.1} | {}B {}] {} ({}kg)",
                        info.name, br, bcount, hp_k, info.bombs_per_base, info.tnt_kg
                    ))
                } else {
                    Some(format!(
                        "{} [{:.1} | {}B {}] {}",
                        info.name, br, bcount, hp_k, info.bombs_per_base
                    ))
                }
            } else {
                self.detected_plane_raw.clone()
            }
        } else {
            None
        };

        if self.cfg.bomb_enabled && self.cfg.bomb_count > 0 {
            let tag = format!("{}x{}", self.cfg.bomb_count, self.cfg.bomb_key);
            base = Some(match base {
                Some(b) => format!("{b} | {tag}"),
                None => tag,
            });
        }
        base
    }

    fn flash(&mut self, text: &str, secs: f64) {
        self.status_flash = text.to_string();
        self.status_flash_until = Some(Instant::now() + Duration::from_secs_f64(secs));
    }

    fn current_earned(&self) -> Option<i32> {
        self.total_score
            .map(|tot| (tot - self.baseline_score.unwrap_or(0)).max(0))
    }

    fn reset_alert_flags(&mut self) {
        self.alert_600_sent = false;
        self.alert_2m_sent = false;
        self.alert_30s_sent = false;
    }

    fn log_current_if_meaningful(&self, reason: &str) {
        if let Some(st) = self.cycle_start {
            let dur = st.elapsed().as_secs_f64();
            if dur >= 10.0 || reason == "15m_end" {
                let total = self.total_score.unwrap_or(0);
                let earned = (total - self.baseline_score.unwrap_or(0)).max(0);
                log_cycle_csv(&self.cfg, earned, total, dur, reason);
            }
        }
    }

    fn reset_cycle(&mut self, set_baseline: bool, label: &str) {
        self.cycle_start = Some(Instant::now());
        self.timer_running = true;
        if set_baseline {
            self.baseline_score = self.total_score;
        }
        self.reset_alert_flags();
        self.flash(label, 2.8);
    }

    fn event_pts(&self, pts: i32) -> i32 {
        (pts as f64 * self.cfg.event_mode_mult * era_multiplier(&self.cfg.event_rank)).round() as i32
    }

    fn display_lines(&self) -> (Option<String>, COLORREF, String, COLORREF) {
        let now = Instant::now();
        let target = self.cfg.target_points;
        let earned_opt = self.current_earned();
        let goal_hit = earned_opt.map(|e| e >= target).unwrap_or(false);

        let (timer_str, mut color) = if self.timer_running {
            if let Some(st) = self.cycle_start {
                let rem = (CYCLE_SECONDS - now.duration_since(st).as_secs_f64()).max(0.0);
                let s = rem.ceil() as i32;
                let c = if goal_hit {
                    COLORREF(0x0000D7FF) // Gold (#FFD700)
                } else if rem <= 30.0 {
                    COLORREF(0x004444FF) // Red (#FF4444)
                } else if rem <= 120.0 {
                    COLORREF(0x0000AAFF) // Orange-yellow (#FFAA00)
                } else {
                    COLORREF(0x0000FF00) // Green (#00FF00)
                };
                (format!("{:02}:{:02}", s / 60, s % 60), c)
            } else {
                ("15:00".to_string(), COLORREF(0x0000FF00))
            }
        } else if self.api_connected {
            ("15:00".to_string(), COLORREF(0x0000FF00))
        } else {
            ("--:--".to_string(), COLORREF(0x0000FF00))
        };

        if goal_hit && !self.timer_running {
            color = COLORREF(0x0000D7FF);
        }

        let flash_active = self
            .status_flash_until
            .map(|u| now < u)
            .unwrap_or(false)
            && !self.status_flash.is_empty();

        let main_line = if flash_active {
            format!("{} {}", self.status_flash, timer_str)
        } else if let Some(earned) = earned_opt {
            let pct = reward_pct_planes(earned);
            format!("{}/{} {}% {}", earned, target, pct, timer_str)
        } else {
            format!("{} {} {}", tr("Wciśnij", "Press"), self.cfg.hotkeys.score, timer_str)
        };

        let top_line = if self.cfg.show_event_points {
            let mult = era_multiplier(&self.cfg.event_rank);
            if let Some(total) = self.total_score {
                let earned = earned_opt.unwrap_or(0);
                let pct = reward_pct_planes(earned);
                let mut parts = format!(
                    "EV +{} ({}) [{}]",
                    self.event_pts(earned),
                    self.event_pts(total),
                    self.cfg.event_rank
                );
                if self.cfg.sl_per_min > 0 {
                    let sl = ((self.cfg.sl_per_min as f64) * 15.0 * (pct as f64 / 100.0)).round() as i32;
                    parts.push_str(&format!(" | ~{} SL", format_compact(sl)));
                }
                if self.cfg.rp_per_min > 0 {
                    let rp = ((self.cfg.rp_per_min as f64) * 15.0 * (pct as f64 / 100.0)).round() as i32;
                    parts.push_str(&format!(" | ~{} RP", format_compact(rp)));
                }
                Some(parts)
            } else {
                Some(format!(
                    "EV [{} x{:.1}] BS x{:.1}",
                    self.cfg.event_rank, mult, self.cfg.event_mode_mult
                ))
            }
        } else {
            None
        };

        let top_color = if goal_hit {
            COLORREF(0x0000D7FF) // Gold
        } else {
            COLORREF(0x00FFCC66) // Soft cyan-lime
        };

        (top_line, top_color, main_line, color)
    }
}

// ---------------------------------------------------------------------------
// Win32 Native Screen Capture (BGRA8)
// ---------------------------------------------------------------------------

struct BgraImage {
    width: usize,
    height: usize,
    data: Vec<u8>, // BGRA8, row-major top-down
}

impl BgraImage {
    fn crop(&self, x1: usize, y1: usize, x2: usize, y2: usize) -> BgraImage {
        let cx1 = x1.min(self.width);
        let cy1 = y1.min(self.height);
        let cx2 = x2.min(self.width).max(cx1);
        let cy2 = y2.min(self.height).max(cy1);
        let cw = cx2 - cx1;
        let ch = cy2 - cy1;
        let mut out = vec![0u8; cw * ch * 4];
        for y in 0..ch {
            let src_off = ((cy1 + y) * self.width + cx1) * 4;
            let dst_off = y * cw * 4;
            out[dst_off..dst_off + cw * 4]
                .copy_from_slice(&self.data[src_off..src_off + cw * 4]);
        }
        BgraImage {
            width: cw,
            height: ch,
            data: out,
        }
    }

    fn resize_bilinear(&self, new_w: usize, new_h: usize) -> BgraImage {
        if self.width == 0 || self.height == 0 || new_w == 0 || new_h == 0 {
            return BgraImage {
                width: 0,
                height: 0,
                data: Vec::new(),
            };
        }
        let mut out = vec![0u8; new_w * new_h * 4];
        let x_ratio = (self.width as f32) / (new_w as f32);
        let y_ratio = (self.height as f32) / (new_h as f32);
        for y in 0..new_h {
            let sy = (y as f32 + 0.5) * y_ratio - 0.5;
            let y0 = sy.floor().max(0.0) as usize;
            let y1 = (y0 + 1).min(self.height - 1);
            let wy = (sy - y0 as f32).clamp(0.0, 1.0);
            for x in 0..new_w {
                let sx = (x as f32 + 0.5) * x_ratio - 0.5;
                let x0 = sx.floor().max(0.0) as usize;
                let x1 = (x0 + 1).min(self.width - 1);
                let wx = (sx - x0 as f32).clamp(0.0, 1.0);

                let i00 = (y0 * self.width + x0) * 4;
                let i10 = (y0 * self.width + x1) * 4;
                let i01 = (y1 * self.width + x0) * 4;
                let i11 = (y1 * self.width + x1) * 4;
                let di = (y * new_w + x) * 4;

                for c in 0..3 {
                    let top = self.data[i00 + c] as f32 * (1.0 - wx)
                        + self.data[i10 + c] as f32 * wx;
                    let bot = self.data[i01 + c] as f32 * (1.0 - wx)
                        + self.data[i11 + c] as f32 * wx;
                    out[di + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
                }
                out[di + 3] = 255;
            }
        }
        BgraImage {
            width: new_w,
            height: new_h,
            data: out,
        }
    }
}

fn capture_screen() -> Option<BgraImage> {
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        let hdc_screen = GetDC(HWND::default());
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbmp = CreateCompatibleBitmap(hdc_screen, w, h);
        let old = SelectObject(hdc_mem, HGDIOBJ(hbmp.0));

        let ok = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, 0, 0, SRCCOPY).is_ok();
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        if ok {
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut _),
                &mut bi,
                DIB_RGB_COLORS,
            );
        }

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(HWND::default(), hdc_screen);

        if ok {
            Some(BgraImage {
                width: w as usize,
                height: h as usize,
                data: buf,
            })
        } else {
            None
        }
    }
}

/// Scores how strongly a cropped square matches WT's 8x8 dark tactical map grid.
fn map_grid_score(crop: &BgraImage) -> (usize, usize) {
    if crop.width < 120 || crop.height < 120 {
        return (0, 0);
    }
    let w = crop.width;
    let h = crop.height;
    let luma = |x: usize, y: usize| -> f32 {
        let i = (y * w + x) * 4;
        0.114 * crop.data[i] as f32 + 0.587 * crop.data[i + 1] as f32 + 0.299 * crop.data[i + 2] as f32
    };

    let mut sum = 0.0f32;
    let mut cnt = 0usize;
    let step = (w / 24).max(1);
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            sum += luma(x, y);
            cnt += 1;
        }
    }
    let avg = sum / cnt.max(1) as f32;
    if !(12.0..=170.0).contains(&avg) {
        return (0, 0);
    }

    let mut v_hits = 0usize;
    let sample_step_y = (h / 40).max(1);
    for k in 1..8usize {
        let cx = (w * k) / 8;
        let lx = cx.saturating_sub(6);
        let rx = (cx + 6).min(w - 1);
        let mut line_sum = 0.0f32;
        let mut nbr_sum = 0.0f32;
        let mut n = 0usize;
        for y in (8..h - 8).step_by(sample_step_y) {
            line_sum += luma(cx, y).min(luma(cx.saturating_sub(1), y)).min(luma((cx + 1).min(w - 1), y));
            nbr_sum += 0.5 * (luma(lx, y) + luma(rx, y));
            n += 1;
        }
        if n > 0 && (nbr_sum / n as f32) - (line_sum / n as f32) > 6.5 {
            v_hits += 1;
        }
    }

    let mut h_hits = 0usize;
    let sample_step_x = (w / 40).max(1);
    for k in 1..8usize {
        let cy = (h * k) / 8;
        let ty = cy.saturating_sub(6);
        let by = (cy + 6).min(h - 1);
        let mut line_sum = 0.0f32;
        let mut nbr_sum = 0.0f32;
        let mut n = 0usize;
        for x in (8..w - 8).step_by(sample_step_x) {
            line_sum += luma(x, cy).min(luma(x, cy.saturating_sub(1))).min(luma(x, (cy + 1).min(h - 1)));
            nbr_sum += 0.5 * (luma(x, ty) + luma(x, by));
            n += 1;
        }
        if n > 0 && (nbr_sum / n as f32) - (line_sum / n as f32) > 6.5 {
            h_hits += 1;
        }
    }

    (v_hits, h_hits)
}

/// Counts bright white/light pixels in interior (helps pick frame where blinking player marker is ON).
fn count_bright_marker_px(crop: &BgraImage) -> usize {
    let w = crop.width;
    let h = crop.height;
    let x1 = w / 12;
    let x2 = w - w / 12;
    let y1 = h / 12;
    let y2 = h - h / 12;
    let mut cnt = 0usize;
    for y in (y1..y2).step_by(2) {
        for x in (x1..x2).step_by(2) {
            let i = (y * w + x) * 4;
            let b = crop.data[i];
            let g = crop.data[i + 1];
            let r = crop.data[i + 2];
            if r >= 210 && g >= 210 && b >= 210 {
                cnt += 1;
            }
        }
    }
    cnt
}

/// Tries configured spawn-menu crop and common in-flight map positions (16:10 & 16:9).
fn find_best_map_crop(img: &BgraImage, configured: [f32; 4], force: bool) -> Option<(BgraImage, &'static str)> {
    let w = img.width as f32;
    let h = img.height as f32;
    let crop_of = |r: [f32; 4]| -> BgraImage {
        img.crop(
            (w * r[0]) as usize,
            (h * r[1]) as usize,
            (w * r[2]) as usize,
            (h * r[3]) as usize,
        )
    };

    let candidates: [([f32; 4], &'static str); 5] = [
        (configured, "config"),
        ([0.255, 0.155, 0.745, 0.945], "center_16x10"),
        ([0.300, 0.155, 0.790, 0.945], "mid_right_16x10"),
        ([0.275, 0.160, 0.725, 0.960], "center_16x9"),
        ([0.045, 0.155, 0.535, 0.945], "left_16x10"),
    ];

    let mut best: Option<(usize, BgraImage, &'static str)> = None;
    for (rect, name) in candidates {
        let c = crop_of(rect);
        let (vh, hh) = map_grid_score(&c);
        if vh >= 2 && hh >= 2 {
            let score = vh + hh;
            if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, c, name));
            }
        }
    }

    if let Some((_, c, name)) = best {
        return Some((c, name));
    }
    if force {
        return Some((crop_of(configured), "forced"));
    }
    None
}

fn is_wt_foreground() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return false;
        }
        let mut title = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut title);
        if len <= 0 {
            return false;
        }
        String::from_utf16_lossy(&title[..len as usize])
            .to_lowercase()
            .contains("war thunder")
    }
}

// ---------------------------------------------------------------------------
// Pure Rust BGR -> HSV (0..180, 0..255, 0..255)
// ---------------------------------------------------------------------------

#[inline]
fn bgr_to_hsv(b: u8, g: u8, r: u8) -> (u8, u8, u8) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let cmax = rf.max(gf).max(bf);
    let cmin = rf.min(gf).min(bf);
    let diff = cmax - cmin;
    let h = if diff < 1e-6 {
        0.0
    } else if (cmax - rf).abs() < 1e-6 {
        (60.0 * ((gf - bf) / diff) + 360.0) % 360.0
    } else if (cmax - gf).abs() < 1e-6 {
        (60.0 * ((bf - rf) / diff) + 120.0) % 360.0
    } else {
        (60.0 * ((rf - gf) / diff) + 240.0) % 360.0
    };
    let s = if cmax < 1e-6 { 0.0 } else { diff / cmax };
    (
        (h * 0.5).clamp(0.0, 180.0) as u8,
        (s * 255.0).clamp(0.0, 255.0) as u8,
        (cmax * 255.0).clamp(0.0, 255.0) as u8,
    )
}

// ---------------------------------------------------------------------------
// Native In-Process Windows.Media.Ocr
// ---------------------------------------------------------------------------

struct WinOcr {
    engine: OcrEngine,
    debug: bool,
}

impl WinOcr {
    fn new(debug: bool) -> Result<Self, String> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|e| format!("Windows OCR unavailable: {e}"))?;
        let lang = engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .unwrap_or_else(|_| HSTRING::from("unknown"));
        println!("[OCR] Native Windows.Media.Ocr ready (lang={})", lang);
        Ok(Self { engine, debug })
    }

    fn recognize(&self, img: &BgraImage) -> String {
        if img.width == 0 || img.height == 0 {
            return String::new();
        }
        let byte_len = img.data.len() as u32;
        let buffer = match Buffer::Create(byte_len) {
            Ok(b) => b,
            Err(_) => return String::new(),
        };
        if buffer.SetLength(byte_len).is_err() {
            return String::new();
        }
        let raw_ibuf: IBuffer = match buffer.cast() {
            Ok(b) => b,
            Err(_) => return String::new(),
        };
        unsafe {
            let access: IBufferByteAccess = match raw_ibuf.cast() {
                Ok(a) => a,
                Err(_) => return String::new(),
            };
            if let Ok(ptr) = access.Buffer() {
                std::ptr::copy_nonoverlapping(img.data.as_ptr(), ptr, img.data.len());
            } else {
                return String::new();
            }
        }
        let bmp = match SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &raw_ibuf,
            BitmapPixelFormat::Bgra8,
            img.width as i32,
            img.height as i32,
            BitmapAlphaMode::Premultiplied,
        ) {
            Ok(b) => b,
            Err(_) => return String::new(),
        };
        let op = match self.engine.RecognizeAsync(&bmp) {
            Ok(o) => o,
            Err(_) => return String::new(),
        };
        match op.get() {
            Ok(res) => res.Text().map(|s| s.to_string()).unwrap_or_default(),
            Err(_) => String::new(),
        }
    }

    fn check_do_boju_buttons(&self, full: &BgraImage) -> (bool, bool) {
        let w = full.width;
        let h = full.height;

        let check_crop = |crop: &BgraImage, label: &str| -> bool {
            if crop.width < 10 || crop.height < 10 {
                return false;
            }
            let up = crop.resize_bilinear((crop.width * 2).max(200), (crop.height * 2).max(80));
            let raw = self.recognize(&up);
            let txt = raw.to_lowercase().replace(' ', "");
            let hit = [
                "doboj", "dooju", "boju", "oju", "boj", "boi", "anul",
                "tobattle", "battle", "cancel",
            ]
            .iter()
            .any(|k| txt.contains(k));
            if self.debug {
                println!("[DBG] {}: {:?} -> hit={}", label, raw.trim(), hit);
            }
            hit
        };

        let br = full.crop(
            (w as f32 * 0.760) as usize,
            (h as f32 * 0.948) as usize,
            (w as f32 * 0.865) as usize,
            (h as f32 * 0.992) as usize,
        );
        let br_vis = check_crop(&br, "br_btn");
        if br_vis {
            return (false, true);
        }

        let sy1 = (h as f32 * 0.040) as usize;
        let sy2 = (h as f32 * 0.095) as usize;
        let sx1 = (w as f32 * 0.020) as usize;
        let sx2 = (w as f32 * 0.850) as usize;
        let sh = sy2.saturating_sub(sy1);
        let sw = sx2.saturating_sub(sx1);
        let mut col_hits = vec![false; sw];
        let min_col_px = (sh as f32 * 0.35).max(6.0) as usize;

        for x in 0..sw {
            let mut cnt = 0usize;
            for y in 0..sh {
                let i = ((sy1 + y) * w + (sx1 + x)) * 4;
                let (hh, ss, vv) = bgr_to_hsv(full.data[i], full.data[i + 1], full.data[i + 2]);
                if (hh <= 16 || hh >= 168) && ss >= 85 && vv >= 95 {
                    cnt += 1;
                }
            }
            col_hits[x] = cnt > min_col_px;
        }

        let min_bw = (w as f32 * 0.045) as usize;
        let mut start: Option<usize> = None;
        let mut idx = 0usize;
        let mut top_vis = false;
        for x in 0..=sw {
            let active = x < sw && col_hits[x];
            if active && start.is_none() {
                start = Some(x);
            } else if !active {
                if let Some(st) = start.take() {
                    if x - st >= min_bw {
                        idx += 1;
                        let cand = full.crop(
                            sx1 + st.saturating_sub(4),
                            sy1,
                            (sx1 + x + 4).min(sx2),
                            sy2,
                        );
                        if check_crop(&cand, &format!("top_cand_{}", idx)) {
                            top_vis = true;
                            break;
                        }
                    }
                }
            }
        }
        (top_vis, br_vis)
    }

    fn read_score(&self, full: &BgraImage) -> (Option<i32>, Option<String>, String) {
        let w = full.width;
        let h = full.height;
        let y_start = (h as f32 * SB_Y_MIN) as usize;
        let y_end = (h as f32 * SB_Y_MAX) as usize;
        let sh = y_end.saturating_sub(y_start);
        if sh == 0 || w == 0 {
            return (None, None, "empty_img".to_string());
        }

        let mut row_counts_l = vec![0usize; sh];
        let mut mask = vec![false; sh * w];
        for y in 0..sh {
            let row_off = (y_start + y) * w;
            let mut cnt_l = 0usize;
            for x in 0..w / 2 {
                let i = (row_off + x) * 4;
                let (hh, ss, vv) = bgr_to_hsv(full.data[i], full.data[i + 1], full.data[i + 2]);
                if hh >= ORANGE_H_LOW && hh <= ORANGE_H_HIGH && ss >= ORANGE_S_LOW && vv >= ORANGE_V_LOW {
                    mask[y * w + x] = true;
                    cnt_l += 1;
                }
            }
            row_counts_l[y] = cnt_l;
        }

        let scale_w = w as f32 / 2000.0;
        let min_row_px = (32.0 * scale_w).max(18.0) as usize;
        let min_band_px = (240.0 * scale_w).max(140.0) as usize;
        let min_reg_px = (25.0 * scale_w).max(12.0) as usize;

        let (peak_y, &peak_cnt) = match row_counts_l.iter().enumerate().max_by_key(|(_, c)| *c) {
            Some(v) => v,
            None => return (None, None, "no_orange_row".to_string()),
        };
        if peak_cnt < min_row_px {
            return (None, None, "no_orange_row".to_string());
        }

        let band_half = (0.012 * h as f32).max(10.0) as usize;
        let by1 = peak_y.saturating_sub(band_half);
        let by2 = (peak_y + band_half).min(sh);

        let sc_x1 = (w as f32 * SCORE_COL_LEFT_X1) as usize;
        let sc_x2 = (w as f32 * SCORE_COL_LEFT_X2) as usize;
        let nm_x1 = (w as f32 * 0.36) as usize;
        let nm_x2 = (w as f32 * 0.50) as usize;

        let mut band_px = 0usize;
        let mut score_px = 0usize;
        let mut name_px = 0usize;
        let mut min_x = w;
        let mut max_x = 0usize;
        let mut wy_sum = 0.0f64;

        for y in by1..by2 {
            let mut row_px = 0usize;
            for x in 0..w / 2 {
                if mask[y * w + x] {
                    row_px += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    if x >= sc_x1 && x < sc_x2 {
                        score_px += 1;
                    }
                    if x >= nm_x1 && x < nm_x2 {
                        name_px += 1;
                    }
                }
            }
            band_px += row_px;
            wy_sum += (y as f64) * (row_px as f64);
        }

        if band_px < min_band_px || max_x <= min_x {
            return (None, None, "no_orange_row".to_string());
        }
        let span_ratio = (max_x - min_x) as f32 / w as f32;
        if span_ratio < 0.36 || score_px < min_reg_px || name_px < min_reg_px {
            return (None, None, "no_orange_row".to_string());
        }

        let center_y = y_start + (wy_sum / band_px as f64).round() as usize;
        let half_h = (h as f32 * SCORE_COL_HALF_H).max(12.0) as usize;
        let crop = full.crop(sc_x1, center_y.saturating_sub(half_h), sc_x2, center_y + half_h);
        let up = crop.resize_bilinear((crop.width * 3).max(220), (crop.height * 3).max(80));
        let raw = self.recognize(&up);

        // OCR plane name column on the same orange row (between score and player name)
        let pl_x1 = (w as f32 * 0.232) as usize;
        let pl_x2 = (w as f32 * 0.352) as usize;
        let pl_crop = full.crop(pl_x1, center_y.saturating_sub(half_h), pl_x2, center_y + half_h);
        let pl_up = pl_crop.resize_bilinear((pl_crop.width * 2).max(240), (pl_crop.height * 2).max(70));
        let pl_raw = self.recognize(&pl_up);
        let pl_clean = pl_raw
            .trim()
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '(' && c != ')')
            .to_string();
        let plane_opt = if pl_clean.len() >= 2 && !pl_clean.contains("...") {
            Some(pl_clean)
        } else {
            None
        };

        let mut digits = String::new();
        for ch in raw.chars() {
            match ch {
                '0'..='9' => digits.push(ch),
                '。' | '〇' | '○' | 'o' | 'O' => digits.push('0'),
                _ => {}
            }
        }
        if digits.is_empty() {
            if score_px <= 120 {
                return (Some(0), plane_opt, format!("ok_lone_zero({:?})", raw.trim()));
            }
            return (None, plane_opt, format!("no_digits({:?})", raw.trim()));
        }
        match digits.parse::<i32>() {
            Ok(val) => (Some(val), plane_opt, format!("ok(score_px={})", score_px)),
            Err(_) => (None, plane_opt, format!("parse_err({})", digits)),
        }
    }
}

// ---------------------------------------------------------------------------
// Minimal Raw HTTP GET Client
// ---------------------------------------------------------------------------

fn http_get_body(path: &str, timeout_ms: u64) -> Option<String> {
    let addr: SocketAddr = WT_ADDR.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(timeout_ms)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(timeout_ms)));
    let req = format!(
        "GET {} HTTP/1.0\r\nHost: 127.0.0.1:8111\r\nConnection: close\r\n\r\n",
        path
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).ok()?;
    let split = resp.windows(4).position(|w| w == b"\r\n\r\n")?;
    let header = String::from_utf8_lossy(&resp[..split]);
    if !header.starts_with("HTTP/1.") || !header.contains(" 200") {
        return None;
    }
    Some(String::from_utf8_lossy(&resp[split + 4..]).to_string())
}

fn is_player_death_msg(msg: &str, nick_lower: &str) -> bool {
    if nick_lower.is_empty() {
        return false;
    }
    let ml = msg.to_lowercase();
    if !ml.contains(nick_lower) {
        return false;
    }
    if ml.starts_with(nick_lower) && DEATH_KEYWORDS.iter().any(|k| ml.contains(k)) {
        return true;
    }
    for k in KILL_KEYWORDS {
        if let Some(idx) = ml.find(k) {
            if ml[idx + k.len()..].contains(nick_lower) {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Background Map Capture Helper (instant M capture, no flicker)
// ---------------------------------------------------------------------------

fn crop_looks_too_bright_for_map(crop: &BgraImage) -> bool {
    if crop.width < 40 || crop.height < 40 {
        return true;
    }
    let step_x = (crop.width / 20).max(1);
    let step_y = (crop.height / 20).max(1);
    let mut sum = 0.0f32;
    let mut cnt = 0usize;
    for y in (0..crop.height).step_by(step_y) {
        for x in (0..crop.width).step_by(step_x) {
            let i = (y * crop.width + x) * 4;
            sum += 0.114 * crop.data[i] as f32
                + 0.587 * crop.data[i + 1] as f32
                + 0.299 * crop.data[i + 2] as f32;
            cnt += 1;
        }
    }
    let avg = sum / cnt.max(1) as f32;
    avg > 155.0
}

fn capture_minimap_snapshot(state: &Arc<Mutex<TrackerState>>, check_grid: bool, debug: bool) {
    let crop_rect = state.lock().unwrap().cfg.map_crop;
    if !check_grid {
        thread::sleep(Duration::from_millis(120));
    }

    let chosen = capture_screen().and_then(|img| {
        let w = img.width as f32;
        let h = img.height as f32;
        let crop = img.crop(
            (w * crop_rect[0]) as usize,
            (h * crop_rect[1]) as usize,
            (w * crop_rect[2]) as usize,
            (h * crop_rect[3]) as usize,
        );
        if crop_looks_too_bright_for_map(&crop) {
            if debug {
                println!("[DBG] map frame skipped (too bright / sky)");
            }
            return None;
        }
        if check_grid {
            let (vh, hh) = map_grid_score(&crop);
            if vh < 1 || hh < 1 {
                if debug {
                    println!("[DBG] map frame skipped (grid v={vh}, h={hh})");
                }
                return None;
            }
        }
        Some(crop)
    });

    if let Some(map_crop) = chosen {
        let mut st = state.lock().unwrap();
        if let Some(old) = st.minimap_src.take() {
            st.minimap_prev_src = Some(old);
        }
        st.minimap_src = Some(map_crop);
        st.minimap_version = st.minimap_version.wrapping_add(1);
        if !check_grid {
            st.flash("MAPA ZAPISANA", 1.2);
            println!("[MAP] Saved tactical map snapshot");
        }
    }
}

// ---------------------------------------------------------------------------
// Background Worker
// ---------------------------------------------------------------------------

fn start_worker(state: Arc<Mutex<TrackerState>>, nick: String, debug: bool) {
    thread::spawn(move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let ocr = match WinOcr::new(debug) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("[ERROR] {}", e);
                return;
            }
        };

        let nick_lower = nick.trim().to_lowercase();
        let mut last_dmg_id: i64 = 0;
        if let Some(body) = http_get_body("/hudmsg?lastEvt=0&lastDmg=0", 500) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(arr) = v.get("damage").and_then(|d| d.as_array()) {
                    for d in arr {
                        if let Some(id) = d.get("id").and_then(|x| x.as_i64()) {
                            last_dmg_id = last_dmg_id.max(id);
                        }
                    }
                }
            }
        }

        {
            let (hk, b_cnt, b_key) = {
                let st = state.lock().unwrap();
                (st.cfg.hotkeys.clone(), st.cfg.bomb_count, st.cfg.bomb_key.clone())
            };
            println!(
                "[HOTKEYS] {}=score | {}=reset 15:00 | {}=base 0 | {}=exit",
                hk.score, hk.reset, hk.base_zero, hk.exit
            );
            println!(
                "[HOTKEYS] {}=save mini-map | {}=toggle map | {}=cycle era",
                hk.capture_map, hk.toggle_map, hk.cycle_era
            );
            println!(
                "[HOTKEYS] {}=size | {}=opacity | {}=zoom | {}=pause map | Tray=settings",
                hk.cycle_map_size, hk.cycle_map_opacity, hk.cycle_map_zoom, hk.pause_map
            );
            println!(
                "[BOMBS]   {}=drop x{} ({}) | {}=toggle ON/OFF",
                hk.bomb_trigger, b_cnt, b_key, hk.bomb_toggle
            );
        }

        let mut in_menu = false;
        let mut initialized = false;
        let mut last_ocr_tick = Instant::now() - Duration::from_secs(2);
        let mut last_hold_map_tick = Instant::now() - Duration::from_secs(1);
        let mut hold_map_frames: u32 = 0;
        let mut prev_hk = [false; 14];
        let mut last_tab_run = Instant::now() - Duration::from_secs(1);

        loop {
            if !state.lock().unwrap().running {
                break;
            }

            // Timer rollover & 2:00 / 0:30 sound alerts
            {
                let mut st = state.lock().unwrap();
                if st.timer_running {
                    if let Some(cs) = st.cycle_start {
                        let elapsed = cs.elapsed().as_secs_f64();
                        let rem = CYCLE_SECONDS - elapsed;
                        if rem <= 0.0 {
                            let cfg = st.cfg.clone();
                            let total = st.total_score.unwrap_or(0);
                            let earned = (total - st.baseline_score.unwrap_or(0)).max(0);
                            log_cycle_csv(&cfg, earned, total, elapsed, "15m_end");
                            st.baseline_score = st.total_score;
                            st.cycle_start = Some(Instant::now());
                            st.reset_alert_flags();
                            st.flash("NOWY CYKL", 2.8);
                            println!(
                                "[CYCLE] 15:00 finished -> logged {}/{} | new base={:?} | 15:00 restarted",
                                earned, cfg.target_points, st.baseline_score
                            );
                            play_alert_sound(&cfg, 1000, false);
                        } else if rem <= 30.0 && !st.alert_30s_sent {
                            st.alert_30s_sent = true;
                            let cfg = st.cfg.clone();
                            println!("[ALERT] 0:30 remaining!");
                            play_alert_sound(&cfg, 1100, false);
                        } else if rem <= 120.0 && !st.alert_2m_sent {
                            st.alert_2m_sent = true;
                            let cfg = st.cfg.clone();
                            println!("[ALERT] 2:00 remaining!");
                            play_alert_sound(&cfg, 880, false);
                        }
                    }
                }
            }

            // Fast configurable hotkey polling (50ms)
            unsafe {
                let ctrl_down = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                let shift_down = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let alt_down = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;

                let hk = state.lock().unwrap().cfg.hotkeys.clone();
                let specs = [
                    parse_hotkey(&hk.score),
                    parse_hotkey(&hk.reset),
                    parse_hotkey(&hk.base_zero),
                    parse_hotkey(&hk.exit),
                    parse_hotkey(&hk.capture_map),
                    parse_hotkey(&hk.toggle_map),
                    parse_hotkey(&hk.cycle_era),
                    parse_hotkey(&hk.cycle_map_size),
                    parse_hotkey(&hk.cycle_map_opacity),
                    parse_hotkey(&hk.cycle_map_zoom),
                    parse_hotkey(&hk.bomb_trigger),
                    parse_hotkey(&hk.bomb_toggle),
                    parse_hotkey(&hk.pause_map),
                    parse_hotkey(&hk.reset_score),
                ];

                let cur = [
                    is_hotkey_down(specs[0], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[1], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[2], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[3], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[4], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[5], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[6], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[7], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[8], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[9], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[10], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[11], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[12], ctrl_down, shift_down, alt_down),
                    is_hotkey_down(specs[13], ctrl_down, shift_down, alt_down),
                ];

                let pressed = |idx: usize| cur[idx] && !prev_hk[idx];

                // Exit
                if pressed(3) {
                    println!("[KEY] {} -> Exiting...", hk.exit);
                    state.lock().unwrap().running = false;
                    break;
                }
                // Baseline = 0
                if pressed(2) {
                    let mut st = state.lock().unwrap();
                    st.baseline_score = Some(0);
                    st.flash("BAZA = 0", 2.0);
                    println!("[KEY] {} -> baseline=0", hk.base_zero);
                }
                // Reset 15:00
                if pressed(1) {
                    let mut st = state.lock().unwrap();
                    st.log_current_if_meaningful("manual_reset");
                    st.reset_cycle(true, "RESET 15:00");
                    println!("[KEY] {} -> reset 15:00, baseline={:?}", hk.reset, st.baseline_score);
                }
                // Toggle mini-map
                if pressed(5) {
                    let mut st = state.lock().unwrap();
                    st.cfg.minimap_enabled = !st.cfg.minimap_enabled;
                    save_config(&st.cfg);
                    let on = st.cfg.minimap_enabled;
                    st.flash(if on { "MAPA ON" } else { "MAPA OFF" }, 1.6);
                    println!("[MAP] toggled -> {}", if on { "ON" } else { "OFF" });
                }
                // Cycle era
                if pressed(6) {
                    let mut st = state.lock().unwrap();
                    let next = next_era(&st.cfg.event_rank);
                    st.cfg.event_rank = next.to_string();
                    save_config(&st.cfg);
                    let mult = era_multiplier(&st.cfg.event_rank);
                    st.flash(&format!("ERA {}", next), 1.8);
                    println!("[EVENT] Era -> {} (x{:.1})", next, mult);
                }
                // Cycle mini-map size (240 -> 320 -> 400 -> 480 -> 560 -> 240)
                if pressed(7) {
                    let mut st = state.lock().unwrap();
                    const SIZES: &[i32] = &[240, 320, 400, 480, 560];
                    let next = SIZES
                        .iter()
                        .copied()
                        .find(|&s| s > st.cfg.minimap_size)
                        .unwrap_or(SIZES[0]);
                    st.cfg.minimap_size = next;
                    st.flash(&format!("MAP {}px", next), 1.2);
                    st.minimap_version = st.minimap_version.wrapping_add(1);
                    save_config(&st.cfg);
                    println!("[MAP] size -> {}px", next);
                }
                // Cycle mini-map opacity (25% -> 50% -> 75% -> 100% -> 25%)
                if pressed(8) {
                    let mut st = state.lock().unwrap();
                    const OPACS: &[(u8, u32)] = &[(64, 25), (128, 50), (191, 75), (255, 100)];
                    let &(next_a, next_pct) = OPACS
                        .iter()
                        .find(|&&(a, _)| a > st.cfg.minimap_opacity + 10)
                        .unwrap_or(&OPACS[0]);
                    st.cfg.minimap_opacity = next_a;
                    st.flash(&format!("OPAC {}%", next_pct), 1.2);
                    st.minimap_version = st.minimap_version.wrapping_add(1);
                    save_config(&st.cfg);
                    println!("[MAP] opacity -> {} ({}%)", next_a, next_pct);
                }
                // Cycle mini-map image zoom (100% -> 150% -> 200% -> 300% -> 100%)
                if pressed(9) {
                    let mut st = state.lock().unwrap();
                    const ZOOMS: &[i32] = &[100, 150, 200, 300];
                    let next_z = ZOOMS
                        .iter()
                        .copied()
                        .find(|&z| z > st.cfg.minimap_zoom)
                        .unwrap_or(ZOOMS[0]);
                    st.cfg.minimap_zoom = next_z;
                    st.flash(&format!("ZOOM {}%", next_z), 1.2);
                    st.minimap_version = st.minimap_version.wrapping_add(1);
                    save_config(&st.cfg);
                    println!("[MAP] zoom -> {}%", next_z);
                }
                // Toggle bomb macro ON/OFF
                if pressed(11) {
                    let mut st = state.lock().unwrap();
                    st.cfg.bomb_enabled = !st.cfg.bomb_enabled;
                    save_config(&st.cfg);
                    let on = st.cfg.bomb_enabled;
                    st.flash(if on { "BOMBY ON" } else { "BOMBY OFF" }, 1.6);
                    println!("[BOMB] toggled -> {}", if on { "ON" } else { "OFF" });
                }
                // Trigger bomb drop loop (bomby.ahk port)
                if pressed(10) && is_wt_foreground() {
                    let cfg = state.lock().unwrap().cfg.clone();
                    if !cfg.bomb_enabled {
                        println!(
                            "[BOMB] Trigger ignored: macro is OFF (turn on in Settings or press {})",
                            hk.bomb_toggle
                        );
                    } else if cfg.bomb_count <= 0 {
                        println!("[BOMB] Trigger ignored: bomb_count=0");
                    } else if BOMB_BUSY.load(Ordering::SeqCst) {
                        println!("[BOMB] Trigger ignored: busy/cooldown");
                    } else {
                        state.lock().unwrap().flash(&format!("BOMBY x{}", cfg.bomb_count), 1.5);
                        trigger_bomb_drop(&cfg);
                    }
                }
                // Reset cycle points (earned/600 -> 0/600) without resetting 15:00 timer
                if pressed(13) {
                    let mut st = state.lock().unwrap();
                    st.baseline_score = st.total_score;
                    st.alert_600_sent = false;
                    st.flash("PKT RESET", 1.8);
                    println!("[KEY] {} -> points reset (new base={:?})", hk.reset_score, st.baseline_score);
                }
                // Pause / resume mini-map refresh hotkey
                if pressed(12) {
                    let mut st = state.lock().unwrap();
                    st.cfg.minimap_paused = !st.cfg.minimap_paused;
                    let p = st.cfg.minimap_paused;
                    st.flash(if p { "MAPA PAUZA" } else { "MAPA LIVE" }, 1.6);
                    save_config(&st.cfg);
                    println!("[MAP] pause hotkey ({}) -> {}", hk.pause_map, if p { "ON" } else { "OFF" });
                }
                // Capture mini-map (single capture on M press, OR continuous live capture while holding M)
                let (map_paused, map_hold_live) = {
                    let st = state.lock().unwrap();
                    (st.cfg.minimap_paused, st.cfg.minimap_hold_live)
                };
                if map_hold_live {
                    if cur[4] && is_wt_foreground() {
                        if !prev_hk[4] {
                            // Fresh M press: wait 200ms for map fade-in before capturing
                            hold_map_frames = 0;
                            last_hold_map_tick = Instant::now();
                        } else if !map_paused && last_hold_map_tick.elapsed() >= Duration::from_millis(250) {
                            last_hold_map_tick = Instant::now();
                            capture_minimap_snapshot(&state, false, debug);
                            hold_map_frames = hold_map_frames.saturating_add(1);
                        }
                    } else if prev_hk[4] && !cur[4] && hold_map_frames >= 2 {
                        // Released M: roll back to the second-to-last frame to avoid closing animation/sky
                        let mut st = state.lock().unwrap();
                        if let Some(prev_img) = st.minimap_prev_src.take() {
                            st.minimap_src = Some(prev_img);
                            st.minimap_version = st.minimap_version.wrapping_add(1);
                            println!("[MAP] Released M -> kept second-to-last frame");
                        }
                        hold_map_frames = 0;
                    }
                } else if pressed(4) && is_wt_foreground() {
                    if map_paused {
                        println!("[MAP] Paused -> snapshot kept (press {} to unpause)", hk.pause_map);
                    } else {
                        capture_minimap_snapshot(&state, false, debug);
                    }
                }
                // Read scoreboard score
                if pressed(0) && last_tab_run.elapsed() > Duration::from_millis(450) {
                    last_tab_run = Instant::now();
                    thread::sleep(Duration::from_millis(100));
                    let t0 = Instant::now();
                    if let Some(img) = capture_screen() {
                        let (score, plane_opt, reason) = ocr.read_score(&img);
                        let ms = t0.elapsed().as_millis();
                        if let Some(ref pl) = plane_opt {
                            state.lock().unwrap().apply_detected_plane(pl, "TAB");
                        }
                        if let Some(sc) = score {
                            let mut play_goal = false;
                            let mut cfg_copy = None;
                            {
                                let mut st = state.lock().unwrap();
                                // Ignore spurious OCR 0 readings when we already have a positive score/baseline
                                if sc == 0 && st.total_score.unwrap_or(0) > 0 {
                                    println!("[TAB] Ignored spurious 0 (keeping total={:?}, base={:?})", st.total_score, st.baseline_score);
                                } else {
                                    if let Some(b) = st.baseline_score {
                                        if sc > 0 && sc < b {
                                            st.baseline_score = Some(sc);
                                        }
                                    } else {
                                        st.baseline_score = Some(sc);
                                        st.flash(&format!("BAZA: {}", sc), 2.0);
                                    }
                                    st.total_score = Some(sc);
                                    let base = st.baseline_score.unwrap_or(0);
                                    let earned = (sc - base).max(0);
                                    let target = st.cfg.target_points;
                                    let ev_c = st.event_pts(earned);
                                    let ev_t = st.event_pts(sc);
                                    let pct = reward_pct_planes(earned);
                                    println!(
                                        "[TAB] total={} | base={} | earned={}/{} ({}%) | EV=+{} ({}) [{}] | {}ms",
                                        sc, base, earned, target, pct, ev_c, ev_t, st.cfg.event_rank, ms
                                    );
                                    if earned >= target && !st.alert_600_sent {
                                        st.alert_600_sent = true;
                                        st.flash(&format!("{}+ OK!", target), 2.6);
                                        play_goal = true;
                                        cfg_copy = Some(st.cfg.clone());
                                    }
                                }
                            }
                            if play_goal {
                                if let Some(c) = cfg_copy {
                                    println!("[ALERT] Target reached ({}+ pkt)!", c.target_points);
                                    play_alert_sound(&c, 1320, false);
                                }
                            }
                        } else if reason != "no_orange_row" {
                            println!("[TAB] OCR skipped: {} ({}ms)", reason, ms);
                        }
                    }
                }
                prev_hk = cur;
            }

            // 1.0s API + 'Do boju!' check
            if last_ocr_tick.elapsed() >= Duration::from_secs(1) {
                last_ocr_tick = Instant::now();

                let mut connected = false;
                let mut valid = false;
                if let Some(body) = http_get_body("/state", 350) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                        connected = true;
                        valid = v.get("valid").and_then(|x| x.as_bool()).unwrap_or(false);
                    }
                }
                {
                    let mut st = state.lock().unwrap();
                    st.api_connected = connected;
                    st.in_flight = valid;
                }

                if connected {
                    if let Some(ind_body) = http_get_body("/indicators", 250) {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ind_body) {
                            let ind_valid = v.get("valid").and_then(|x| x.as_bool()).unwrap_or(false);
                            if ind_valid {
                                if let Some(ptype) = v.get("type").and_then(|x| x.as_str()) {
                                    if !ptype.trim().is_empty() {
                                        state.lock().unwrap().apply_detected_plane(ptype, "IND");
                                    }
                                }
                            }
                        }
                    }
                    if let Some(body) = http_get_body(&format!("/hudmsg?lastEvt=0&lastDmg={}", last_dmg_id), 350) {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                            if let Some(arr) = v.get("damage").and_then(|d| d.as_array()) {
                                for d in arr {
                                    if let Some(id) = d.get("id").and_then(|x| x.as_i64()) {
                                        last_dmg_id = last_dmg_id.max(id);
                                    }
                                    if let Some(msg) = d.get("msg").and_then(|x| x.as_str()) {
                                        if let Some(pl) = extract_plane_from_hudmsg(msg, &nick_lower) {
                                            state.lock().unwrap().apply_detected_plane(&pl, "HUD");
                                        }
                                        if is_player_death_msg(msg, &nick_lower) {
                                            println!("[HUD] Death: {} -> STOP 15:00", msg);
                                            let mut st = state.lock().unwrap();
                                            st.log_current_if_meaningful("death");
                                            st.timer_running = false;
                                            st.cycle_start = None;
                                            st.baseline_score = st.total_score;
                                            st.reset_alert_flags();
                                            in_menu = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if !is_wt_foreground() {
                    if debug {
                        println!("[DBG] WT not focused");
                    }
                    thread::sleep(Duration::from_millis(50));
                    continue;
                }

                if let Some(img) = capture_screen() {
                    let (top_vis, br_vis) = ocr.check_do_boju_buttons(&img);
                    let menu_now = top_vis || br_vis;
                    if debug {
                        let running = state.lock().unwrap().timer_running;
                        println!(
                            "[DBG] {}x{} conn={} valid={} top={} br={} in_menu={} running={}",
                            img.width, img.height, connected, valid, top_vis, br_vis, in_menu, running
                        );
                    }
                    if menu_now {
                        if !in_menu || !initialized {
                            println!(
                                "[MENU] 'Do boju!' visible (top={}, br={}) -> STOP 15:00",
                                top_vis, br_vis
                            );
                        }
                        let mut st = state.lock().unwrap();
                        if st.timer_running {
                            st.log_current_if_meaningful("menu");
                        }
                        st.timer_running = false;
                        st.cycle_start = None;
                        st.baseline_score = st.total_score;
                        st.reset_alert_flags();
                        in_menu = true;
                    } else if in_menu {
                        println!("[SPAWN] 'Do boju!' gone -> START 15:00");
                        state.lock().unwrap().reset_cycle(true, "RESPAWN");
                        in_menu = false;
                    } else if !initialized && connected && valid {
                        println!("[SPAWN] Already in flight -> START 15:00");
                        state.lock().unwrap().reset_cycle(true, "START");
                    }
                    initialized = true;
                }
            }

            thread::sleep(Duration::from_millis(50));
        }
    });
}

// ---------------------------------------------------------------------------
// Global UI Handles
// ---------------------------------------------------------------------------

static mut GLOBAL_STATE: Option<Arc<Mutex<TrackerState>>> = None;
static mut MAIN_HWND: HWND = HWND(std::ptr::null_mut());
static mut MINIMAP_HWND: HWND = HWND(std::ptr::null_mut());
static mut SETTINGS_HWND: HWND = HWND(std::ptr::null_mut());
static mut LAST_MINIMAP_VER: u64 = 0;
static mut LAST_MINIMAP_SIZE: i32 = 0;
static mut LAST_MINIMAP_OPACITY: u8 = 0;
static mut MINIMAP_CACHE: Option<BgraImage> = None;

// ---------------------------------------------------------------------------
// System Tray Icon
// ---------------------------------------------------------------------------

unsafe fn add_tray_icon(hwnd: HWND) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
        ..Default::default()
    };
    let tip = format!("WT Sim Buddy v{}", VERSION);
    let tip_u16: Vec<u16> = tip.encode_utf16().collect();
    let len = tip_u16.len().min(nid.szTip.len() - 1);
    nid.szTip[..len].copy_from_slice(&tip_u16[..len]);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let (map_on, map_paused, snd_on, bomb_on) = if let Some(ref s) = GLOBAL_STATE {
        let st = s.lock().unwrap();
        (st.cfg.minimap_enabled, st.cfg.minimap_paused, st.cfg.sound_enabled, st.cfg.bomb_enabled)
    } else {
        (true, false, true, false)
    };

    let _ = AppendMenuW(menu, MF_STRING, IDM_SETTINGS, &HSTRING::from(tr("Ustawienia...", "Settings...")));
    let _ = AppendMenuW(menu, MF_STRING, IDM_CAPTURE_MAP, &HSTRING::from(tr("Zapisz mini-mapę (M)", "Capture mini-map (M)")));
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        IDM_PAUSE_MAP,
        &HSTRING::from(if map_paused {
            tr("Wznów odświeżanie mapy", "Resume mini-map refresh")
        } else {
            tr("Pauza odświeżania mapy", "Pause mini-map refresh")
        }),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        IDM_TOGGLE_MAP,
        &HSTRING::from(if map_on {
            tr("Ukryj mini-mapę (Insert)", "Hide mini-map (Insert)")
        } else {
            tr("Pokaż mini-mapę (Insert)", "Show mini-map (Insert)")
        }),
    );
    let _ = AppendMenuW(menu, MF_STRING, IDM_RESET_TIMER, &HSTRING::from(tr("Reset 15:00 (Delete)", "Reset 15:00 (Delete)")));
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        IDM_TOGGLE_BOMB,
        &HSTRING::from(if bomb_on {
            tr("Makro bomb: WŁ (wyłącz)", "Bomb macro: ON (disable)")
        } else {
            tr("Makro bomb: WYŁ (włącz)", "Bomb macro: OFF (enable)")
        }),
    );
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        IDM_TOGGLE_SOUND,
        &HSTRING::from(if snd_on {
            tr("Wycisz dźwięk", "Mute sound")
        } else {
            tr("Włącz dźwięk", "Unmute sound")
        }),
    );
    let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_CSV, &HSTRING::from(tr("Otwórz log CSV", "Open CSV log")));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, &HSTRING::from(tr("Zamknij (Alt+Delete)", "Exit (Alt+Delete)")));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
}

// ---------------------------------------------------------------------------
// Native Win32 Settings Window (F8)
// ---------------------------------------------------------------------------

unsafe fn read_ctrl_text(parent: HWND, id: i32) -> String {
    let Ok(ctrl) = GetDlgItem(parent, id) else {
        return String::new();
    };
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(ctrl, &mut buf);
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize]).trim().to_string()
}

unsafe fn set_ctrl_font(ctrl: HWND, hfont: HGDIOBJ) {
    let _ = SendMessageW(ctrl, WM_SETFONT, WPARAM(hfont.0 as usize), LPARAM(1));
}

unsafe fn open_settings_window() {
    if !SETTINGS_HWND.0.is_null() {
        let _ = ShowWindow(SETTINGS_HWND, SW_SHOW);
        let _ = SetForegroundWindow(SETTINGS_HWND);
        return;
    }
    let Some(ref st_arc) = GLOBAL_STATE else {
        return;
    };
    let cfg = st_arc.lock().unwrap().cfg.clone();

    let hinst = GetModuleHandleW(None).unwrap();
    let class_name = HSTRING::from("WTSimTrackerRsSettings");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst.into(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hbrBackground: CreateSolidBrush(COLORREF(0x00F0F0F0)),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    RegisterClassW(&wc);

    let hdc_scr = GetDC(HWND::default());
    let dpi = GetDeviceCaps(hdc_scr, LOGPIXELSX).max(96);
    ReleaseDC(HWND::default(), hdc_scr);
    let scale = dpi as f32 / 96.0;
    let sc = |v: i32| -> i32 { (v as f32 * scale).round() as i32 };

    let sw = GetSystemMetrics(SM_CXSCREEN);
    let sh = GetSystemMetrics(SM_CYSCREEN);
    // Compute layout in logical 96-DPI units, then scale
    let btn_y_log = 626;
    let ww = sc(740);
    let wh = sc(btn_y_log + 84);
    let hwnd = CreateWindowExW(
        Default::default(),
        &class_name,
        &HSTRING::from(format!("WT Sim Buddy v{} — {}", VERSION, tr("Ustawienia", "Settings"))),
        WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        (sw - ww) / 2,
        (sh - wh) / 2,
        ww,
        wh,
        None,
        None,
        hinst,
        None,
    )
    .unwrap();
    SETTINGS_HWND = hwnd;

    let font_name = HSTRING::from("Segoe UI");
    let hfont = HGDIOBJ(
        CreateFontW(-sc(13), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, 0, 0, 0, 0, 0, &font_name).0,
    );

    let add_label = |text: &str, x: i32, y: i32, w: i32| {
        if let Ok(c) = CreateWindowExW(
            Default::default(),
            &HSTRING::from("STATIC"),
            &HSTRING::from(text),
            WS_CHILD | WS_VISIBLE,
            sc(x),
            sc(y + 3),
            sc(w),
            sc(22),
            hwnd,
            None,
            hinst,
            None,
        ) {
            set_ctrl_font(c, hfont);
        }
    };

    let add_edit = |val: &str, x: i32, y: i32, w: i32, id: i32| {
        if let Ok(c) = CreateWindowExW(
            Default::default(),
            &HSTRING::from("EDIT"),
            &HSTRING::from(val),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            sc(x),
            sc(y),
            sc(w),
            sc(25),
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(id as isize as *mut _),
            hinst,
            None,
        ) {
            set_ctrl_font(c, hfont);
        }
    };

    let add_chk = |text: &str, checked: bool, x: i32, y: i32, w: i32, id: i32| {
        if let Ok(c) = CreateWindowExW(
            Default::default(),
            &HSTRING::from("BUTTON"),
            &HSTRING::from(text),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            sc(x),
            sc(y),
            sc(w),
            sc(24),
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(id as isize as *mut _),
            hinst,
            None,
        ) {
            set_ctrl_font(c, hfont);
            let _ = SendMessageW(c, BM_SETCHECK, WPARAM(if checked { 1 } else { 0 }), LPARAM(0));
        }
    };

    let mut y = 18;
    add_label(tr("Nick w grze:", "In-game nick:"), 20, y, 165);
    add_edit(&cfg.nick, 195, y, 175, IDC_NICK);

    y += 34;
    add_label(tr("Język / Language:", "Language / Język:"), 20, y, 165);
    if let Ok(cb) = CreateWindowExW(
        Default::default(),
        &HSTRING::from("COMBOBOX"),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
        sc(195),
        sc(y),
        sc(175),
        sc(120),
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_LANGUAGE as isize as *mut _),
        hinst,
        None,
    ) {
        set_ctrl_font(cb, hfont);
        for item_txt in ["Auto (Windows)", "Polski (PL)", "English (EN)"] {
            let item = HSTRING::from(item_txt);
            let _ = SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(item.as_ptr() as isize));
        }
        let sel = match cfg.language.trim().to_ascii_lowercase().as_str() {
            "pl" => 1,
            "en" => 2,
            _ => 0,
        };
        let _ = SendMessageW(cb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    }

    y += 34;
    add_label(tr("Próg punktów cyklu:", "Cycle target points:"), 20, y, 165);
    add_edit(&cfg.target_points.to_string(), 195, y, 175, IDC_TARGET);

    y += 34;
    add_label(tr("Era samolotu:", "Aircraft rank:"), 20, y, 165);
    if let Ok(cb) = CreateWindowExW(
        Default::default(),
        &HSTRING::from("COMBOBOX"),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
        sc(195),
        sc(y),
        sc(175),
        sc(140),
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_ERA as isize as *mut _),
        hinst,
        None,
    ) {
        set_ctrl_font(cb, hfont);
        for (name, mult) in ERAS {
            let item = HSTRING::from(format!("{} (x{:.1})", name, mult));
            let _ = SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(item.as_ptr() as isize));
        }
        let _ = SendMessageW(cb, CB_SETCURSEL, WPARAM(era_index(&cfg.event_rank)), LPARAM(0));
    }

    y += 34;
    add_label(tr("Mnożnik trybu (BS=2.3):", "Mode mult (SB=2.3):"), 20, y, 165);
    add_edit(&format!("{:.1}", cfg.event_mode_mult), 195, y, 175, IDC_MODE_MULT);

    y += 34;
    add_label(tr("Rozmiar mini-mapy (px):", "Mini-map size (px):"), 20, y, 165);
    add_edit(&cfg.minimap_size.to_string(), 195, y, 175, IDC_MAP_SIZE);

    y += 34;
    add_label(tr("Opacity mini-mapy (%):", "Mini-map opacity (%):"), 20, y, 165);
    let pct = (cfg.minimap_opacity as f32 / 255.0 * 100.0).round() as u32;
    add_edit(&pct.to_string(), 195, y, 175, IDC_MAP_OPACITY);

    y += 34;
    add_label(tr("SL/min (z karty, 0=off):", "SL/min (card, 0=off):"), 20, y, 165);
    add_edit(&cfg.sl_per_min.to_string(), 195, y, 175, IDC_SL_PER_MIN);

    y += 34;
    add_label(tr("RP/min (opcj., 0=off):", "RP/min (opt., 0=off):"), 20, y, 165);
    add_edit(&cfg.rp_per_min.to_string(), 195, y, 175, IDC_RP_PER_MIN);

    y += 34;
    add_label(tr("Liczba bomb (zrzutów):", "Bomb drop count:"), 20, y, 165);
    add_edit(&cfg.bomb_count.to_string(), 195, y, 175, IDC_BOMB_COUNT);

    y += 34;
    add_label(tr("Klawisz bomby:", "Bomb release key:"), 20, y, 165);
    add_edit(&cfg.bomb_key, 195, y, 175, IDC_BOMB_KEY);

    y += 34;
    add_label(tr("Liczba baz (3 lub 4):", "Base count (3 or 4):"), 20, y, 165);
    if let Ok(cb) = CreateWindowExW(
        Default::default(),
        &HSTRING::from("COMBOBOX"),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
        sc(195),
        sc(y),
        sc(175),
        sc(100),
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_BASE_COUNT as isize as *mut _),
        hinst,
        None,
    ) {
        set_ctrl_font(cb, hfont);
        let b_opts = [
            tr("4 bazy (SB EC)", "4 bases (SB EC)"),
            tr("3 bazy (więcej HP niskie BR)", "3 bases (more HP low BR)"),
        ];
        for item_txt in b_opts {
            let item = HSTRING::from(item_txt);
            let _ = SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(item.as_ptr() as isize));
        }
        let sel = if cfg.base_count == 3 { 1 } else { 0 };
        let _ = SendMessageW(cb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    }

    y += 34;
    add_label(tr("BR meczu (0=auto):", "Match BR (0=auto):"), 20, y, 165);
    add_edit(
        &if cfg.match_br_override > 0.0 {
            format!("{:.1}", cfg.match_br_override)
        } else {
            "0".to_string()
        },
        195,
        y,
        175,
        IDC_MATCH_BR,
    );

    y += 38;
    add_chk(tr("Pokaż pkt eventowe", "Show event pts"), cfg.show_event_points, 20, y, 170, IDC_CHK_EVENT);
    add_chk(tr("Alerty dźwiękowe", "Sound alerts"), cfg.sound_enabled, 200, y, 170, IDC_CHK_SOUND);

    y += 28;
    add_chk(tr("Mini-mapa aktywna", "Mini-map enabled"), cfg.minimap_enabled, 20, y, 170, IDC_CHK_MINIMAP);
    add_chk(tr("Zapisuj cykle CSV", "Log cycles CSV"), cfg.log_cycles, 200, y, 170, IDC_CHK_CSV);

    y += 28;
    add_chk(tr("Włącz makro bomb (ON)", "Enable bomb macro"), cfg.bomb_enabled, 20, y, 175, IDC_CHK_BOMB);
    add_chk(tr("Live gdy trzymam M", "Live while holding M"), cfg.minimap_hold_live, 200, y, 175, IDC_CHK_MAP_HOLD_LIVE);

    // Manual recovery overrides (explicit buttons so live state isn't overwritten while typing)
    let (cur_timer_str, cur_base_str, cur_tot_str) = {
        let st = st_arc.lock().unwrap();
        let ts = if st.timer_running {
            if let Some(cs) = st.cycle_start {
                let rem = (CYCLE_SECONDS - cs.elapsed().as_secs_f64()).max(0.0).ceil() as i32;
                format!("{:02}:{:02}", rem / 60, rem % 60)
            } else {
                "15:00".to_string()
            }
        } else {
            "15:00".to_string()
        };
        (
            ts,
            st.baseline_score.unwrap_or(0).to_string(),
            st.total_score.unwrap_or(0).to_string(),
        )
    };

    y += 34;
    add_label("Timer (MM:SS):", 20, y, 115);
    add_edit(&cur_timer_str, 140, y, 115, IDC_MANUAL_TIMER);
    if let Ok(b) = CreateWindowExW(
        Default::default(),
        &HSTRING::from("BUTTON"),
        &HSTRING::from(tr("Ustaw timer", "Set timer")),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        sc(265),
        sc(y - 1),
        sc(105),
        sc(27),
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_BTN_SET_TIMER as isize as *mut _),
        hinst,
        None,
    ) {
        set_ctrl_font(b, hfont);
    }

    y += 32;
    add_label(tr("Baza / Suma pkt:", "Base / Total pts:"), 20, y, 115);
    add_edit(&cur_base_str, 140, y, 54, IDC_MANUAL_BASE);
    add_edit(&cur_tot_str, 200, y, 55, IDC_MANUAL_TOTAL);
    if let Ok(b) = CreateWindowExW(
        Default::default(),
        &HSTRING::from("BUTTON"),
        &HSTRING::from(tr("Ustaw pkt", "Set pts")),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        sc(265),
        sc(y - 1),
        sc(105),
        sc(27),
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_BTN_SET_PTS as isize as *mut _),
        hinst,
        None,
    ) {
        set_ctrl_font(b, hfont);
    }

    // Right column: configurable hotkeys
    add_label(tr("Skróty klawiszowe (Esc = usuń):", "Hotkeys (Esc = clear):"), 405, 18, 300);
    let hk_rows: [(&str, &str, i32); 14] = [
        (tr("Odczyt wyniku:", "Read score:"), &cfg.hotkeys.score, IDC_HK_SCORE),
        (tr("Reset 15:00:", "Reset 15:00:"), &cfg.hotkeys.reset, IDC_HK_RESET),
        (tr("Reset pkt/600:", "Reset pts/600:"), &cfg.hotkeys.reset_score, IDC_HK_RESET_PTS),
        (tr("Baza = 0:", "Base = 0:"), &cfg.hotkeys.base_zero, IDC_HK_BASE0),
        (tr("Zamknij:", "Exit:"), &cfg.hotkeys.exit, IDC_HK_EXIT),
        (tr("Zapisz mini-mapę:", "Capture map:"), &cfg.hotkeys.capture_map, IDC_HK_MAP),
        (tr("Pauza mapy:", "Pause map:"), &cfg.hotkeys.pause_map, IDC_HK_MAP_PAUSE),
        (tr("Pokaż/ukryj mapę:", "Toggle map:"), &cfg.hotkeys.toggle_map, IDC_HK_MAP_TOG),
        (tr("Zmień erę:", "Cycle rank:"), &cfg.hotkeys.cycle_era, IDC_HK_ERA),
        (tr("Rozmiar mapy:", "Map size:"), &cfg.hotkeys.cycle_map_size, IDC_HK_SZ_CYCLE),
        (tr("Opacity mapy:", "Map opacity:"), &cfg.hotkeys.cycle_map_opacity, IDC_HK_OP_CYCLE),
        (tr("Zoom mapy:", "Map zoom:"), &cfg.hotkeys.cycle_map_zoom, IDC_HK_ZOOM_CYCLE),
        (tr("Zrzut bomb:", "Drop bombs:"), &cfg.hotkeys.bomb_trigger, IDC_HK_BOMB_TRIG),
        (tr("Wł/wył bomby:", "Toggle bombs:"), &cfg.hotkeys.bomb_toggle, IDC_HK_BOMB_TOG),
    ];
    let mut hy = 46;
    for (lbl, val, id) in hk_rows {
        add_label(lbl, 405, hy, 140);
        add_edit(val, 550, hy, 145, id);
        hy += 30;
    }

    let by = btn_y_log.max(hy + 14).max(y + 38);
    for (label, x, w, id) in [
        (tr("Test dźwięku", "Test sound"), 20, 120, IDC_BTN_TEST_SND),
        (tr("Zamknij", "Close"), 585, 110, IDC_BTN_CANCEL),
    ] {
        if let Ok(b) = CreateWindowExW(
            Default::default(),
            &HSTRING::from("BUTTON"),
            &HSTRING::from(label),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            sc(x),
            sc(by),
            sc(w),
            sc(32),
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(id as isize as *mut _),
            hinst,
            None,
        ) {
            set_ctrl_font(b, hfont);
        }
    }

    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    SETTINGS_READY = true;
}

fn is_hotkey_edit_id(id: i32) -> bool {
    id == IDC_BOMB_KEY || (IDC_HK_SCORE..=IDC_HK_RESET_PTS).contains(&id)
}

fn vk_to_hotkey_name(vk: i32) -> Option<String> {
    match vk {
        0x09 => Some("Tab".to_string()),
        0x2E => Some("Delete".to_string()),
        0x2D => Some("Insert".to_string()),
        0x24 => Some("Home".to_string()),
        0x23 => Some("End".to_string()),
        0x21 => Some("PgUp".to_string()),
        0x22 => Some("PgDn".to_string()),
        0x20 => Some("Space".to_string()),
        0x0D => Some("Enter".to_string()),
        0x08 => Some("Backspace".to_string()),
        0x26 => Some("Up".to_string()),
        0x28 => Some("Down".to_string()),
        0x25 => Some("Left".to_string()),
        0x27 => Some("Right".to_string()),
        0x13 => Some("Pause".to_string()),
        0x91 => Some("ScrollLock".to_string()),
        0x14 => Some("CapsLock".to_string()),
        0x90 => Some("NumLock".to_string()),
        0x6B => Some("NumpadAdd".to_string()),
        0x6D => Some("NumpadSub".to_string()),
        0x6A => Some("NumpadMult".to_string()),
        0x6F => Some("NumpadDiv".to_string()),
        0x60..=0x69 => Some(format!("Numpad{}", vk - 0x60)),
        0x70..=0x7B => Some(format!("F{}", vk - 0x6F)),
        0xBD => Some("-".to_string()),
        0xBB => Some("=".to_string()),
        0xBC => Some(",".to_string()),
        0xBE => Some(".".to_string()),
        0xBA => Some(";".to_string()),
        0xDE => Some("'".to_string()),
        0xBF => Some("/".to_string()),
        0xDC => Some("\\".to_string()),
        0xDB => Some("[".to_string()),
        0xDD => Some("]".to_string()),
        0xC0 => Some("`".to_string()),
        0x30..=0x39 => Some(((vk as u8) as char).to_string()),
        0x41..=0x5A => Some(((vk as u8) as char).to_string()),
        _ => None,
    }
}

static mut CAPTURE_HK_ID: i32 = 0;
static mut CAPTURE_HK_PREV: Option<String> = None;
static mut CAPTURE_MOD_PENDING: i32 = 0;
static mut SETTINGS_READY: bool = false;

unsafe fn apply_and_save_settings(hwnd: HWND, flash_msg: bool) {
    if !SETTINGS_READY {
        return;
    }
    let Some(ref s) = GLOBAL_STATE else {
        return;
    };
    let mut st = s.lock().unwrap();
    let nick = read_ctrl_text(hwnd, IDC_NICK);
    if !nick.is_empty() {
        st.cfg.nick = nick;
    }
    if let Ok(t) = read_ctrl_text(hwnd, IDC_TARGET).parse::<i32>() {
        st.cfg.target_points = t.max(1);
    }
    if let Ok(cb) = GetDlgItem(hwnd, IDC_ERA) {
        let idx = SendMessageW(cb, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        if idx >= 0 && (idx as usize) < ERAS.len() {
            st.cfg.event_rank = ERAS[idx as usize].0.to_string();
        }
    }
    if let Ok(m) = read_ctrl_text(hwnd, IDC_MODE_MULT).replace(',', ".").parse::<f64>() {
        st.cfg.event_mode_mult = m.clamp(0.1, 10.0);
    }
    if let Ok(sz) = read_ctrl_text(hwnd, IDC_MAP_SIZE).parse::<i32>() {
        st.cfg.minimap_size = sz.clamp(140, 720);
    }
    if let Ok(pct) = read_ctrl_text(hwnd, IDC_MAP_OPACITY).parse::<f32>() {
        let alpha = ((pct.clamp(15.0, 100.0) / 100.0) * 255.0).round() as u8;
        st.cfg.minimap_opacity = alpha.clamp(40, 255);
    }
    if let Ok(sl) = read_ctrl_text(hwnd, IDC_SL_PER_MIN).parse::<i32>() {
        st.cfg.sl_per_min = sl.max(0);
    }
    if let Ok(rp) = read_ctrl_text(hwnd, IDC_RP_PER_MIN).parse::<i32>() {
        st.cfg.rp_per_min = rp.max(0);
    }
    if let Ok(bc) = read_ctrl_text(hwnd, IDC_BOMB_COUNT).parse::<i32>() {
        st.cfg.bomb_count = bc.clamp(0, 100);
    }
    let bkey = read_ctrl_text(hwnd, IDC_BOMB_KEY);
    if bkey != "Wciśnij klawisz..." && bkey != "Press a key..." {
        if bkey.is_empty() || parse_hotkey(&bkey).is_some() {
            st.cfg.bomb_key = bkey;
        }
    }
    if let Ok(cb) = GetDlgItem(hwnd, IDC_BASE_COUNT) {
        let sel = SendMessageW(cb, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        st.cfg.base_count = if sel == 1 { 3 } else { 4 };
    }
    if let Ok(cb) = GetDlgItem(hwnd, IDC_LANGUAGE) {
        let sel = SendMessageW(cb, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        let lang = match sel {
            1 => "pl",
            2 => "en",
            _ => "auto",
        };
        st.cfg.language = lang.to_string();
        update_lang_flag(lang);
    }
    if let Ok(br) = read_ctrl_text(hwnd, IDC_MATCH_BR).replace(',', ".").parse::<f32>() {
        st.cfg.match_br_override = if br <= 0.0 { 0.0 } else { br.clamp(1.0, 15.0) };
    }
    let is_chk = |cid: i32| -> bool {
        GetDlgItem(hwnd, cid)
            .map(|c| SendMessageW(c, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1)
            .unwrap_or(false)
    };
    st.cfg.show_event_points = is_chk(IDC_CHK_EVENT);
    st.cfg.sound_enabled = is_chk(IDC_CHK_SOUND);
    st.cfg.minimap_enabled = is_chk(IDC_CHK_MINIMAP);
    st.cfg.log_cycles = is_chk(IDC_CHK_CSV);
    st.cfg.bomb_enabled = is_chk(IDC_CHK_BOMB);
    st.cfg.minimap_hold_live = is_chk(IDC_CHK_MAP_HOLD_LIVE);

    let read_hk = |cid: i32, current: &mut String| {
        if CAPTURE_HK_ID == cid {
            return;
        }
        let s = read_ctrl_text(hwnd, cid);
        if s == "Wciśnij klawisz..." || s == "Press a key..." {
            return;
        }
        if s.is_empty() {
            *current = String::new();
        } else if parse_hotkey(&s).is_some() {
            *current = s;
        }
    };
    read_hk(IDC_HK_SCORE, &mut st.cfg.hotkeys.score);
    read_hk(IDC_HK_RESET, &mut st.cfg.hotkeys.reset);
    read_hk(IDC_HK_BASE0, &mut st.cfg.hotkeys.base_zero);
    read_hk(IDC_HK_EXIT, &mut st.cfg.hotkeys.exit);
    read_hk(IDC_HK_MAP, &mut st.cfg.hotkeys.capture_map);
    read_hk(IDC_HK_MAP_TOG, &mut st.cfg.hotkeys.toggle_map);
    read_hk(IDC_HK_ERA, &mut st.cfg.hotkeys.cycle_era);
    read_hk(IDC_HK_SZ_CYCLE, &mut st.cfg.hotkeys.cycle_map_size);
    read_hk(IDC_HK_OP_CYCLE, &mut st.cfg.hotkeys.cycle_map_opacity);
    read_hk(IDC_HK_ZOOM_CYCLE, &mut st.cfg.hotkeys.cycle_map_zoom);
    read_hk(IDC_HK_BOMB_TRIG, &mut st.cfg.hotkeys.bomb_trigger);
    read_hk(IDC_HK_BOMB_TOG, &mut st.cfg.hotkeys.bomb_toggle);
    read_hk(IDC_HK_MAP_PAUSE, &mut st.cfg.hotkeys.pause_map);
    read_hk(IDC_HK_RESET_PTS, &mut st.cfg.hotkeys.reset_score);

    st.minimap_version = st.minimap_version.wrapping_add(1);
    if flash_msg {
        st.flash("ZAPISANO", 1.8);
    }
    save_config(&st.cfg);
}

unsafe fn set_ctrl_text(parent: HWND, id: i32, text: &str) {
    if let Ok(ctrl) = GetDlgItem(parent, id) {
        let _ = SetWindowTextW(ctrl, &HSTRING::from(text));
    }
}

unsafe fn cancel_hotkey_capture(hwnd: HWND) {
    if CAPTURE_HK_ID != 0 {
        if let Some(prev) = CAPTURE_HK_PREV.take() {
            set_ctrl_text(hwnd, CAPTURE_HK_ID, &prev);
        }
        CAPTURE_HK_ID = 0;
        CAPTURE_MOD_PENDING = 0;
        let _ = KillTimer(hwnd, 99);
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    const EN_SETFOCUS: u32 = 0x0100;
    const EN_KILLFOCUS: u32 = 0x0200;
    let capture_text = tr("Wciśnij klawisz...", "Press a key...");

    match msg {
        WM_TIMER if wp.0 == 99 => {
            if CAPTURE_HK_ID == 0 {
                let _ = KillTimer(hwnd, 99);
                return LRESULT(0);
            }
            // Esc clears / unassigns this hotkey completely
            if (GetAsyncKeyState(0x1B) as u16 & 0x8000) != 0 {
                let target_id = CAPTURE_HK_ID;
                CAPTURE_HK_ID = 0;
                CAPTURE_HK_PREV = None;
                CAPTURE_MOD_PENDING = 0;
                let _ = KillTimer(hwnd, 99);
                set_ctrl_text(hwnd, target_id, "");
                apply_and_save_settings(hwnd, false);
                if let Ok(close_btn) = GetDlgItem(hwnd, IDC_BTN_CANCEL) {
                    let _ = SetFocus(close_btn);
                }
                return LRESULT(0);
            }
            let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;

            let candidates: &[i32] = &[
                VK_NUMPAD_ENTER,
                0x09, 0x2E, 0x2D, 0x24, 0x23, 0x21, 0x22, 0x20, 0x0D, 0x08,
                0x26, 0x28, 0x25, 0x27, 0x13, 0x91, 0x14, 0x90, 0x6B, 0x6D, 0x6A, 0x6F,
                0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
                0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B,
                0xBD, 0xBB, 0xBC, 0xBE, 0xBA, 0xDE, 0xBF, 0xDC, 0xDB, 0xDD, 0xC0,
                0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
                0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D,
                0x4E, 0x4F, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A,
            ];
            let mut matched_regular = false;
            for &vk in candidates {
                let down = if vk == VK_NUMPAD_ENTER {
                    NUMPAD_ENTER_DOWN.load(Ordering::Relaxed)
                } else if vk == 0x0D {
                    MAIN_ENTER_DOWN.load(Ordering::Relaxed)
                } else {
                    (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
                };
                if down {
                    let key_opt = if vk == VK_NUMPAD_ENTER {
                        Some("NumpadEnter".to_string())
                    } else {
                        vk_to_hotkey_name(vk)
                    };
                    if let Some(key_name) = key_opt {
                        let mut parts = Vec::new();
                        if CAPTURE_HK_ID != IDC_BOMB_KEY {
                            if ctrl { parts.push("Ctrl"); }
                            if shift { parts.push("Shift"); }
                            if alt { parts.push("Alt"); }
                        }
                        parts.push(&key_name);
                        let combo = parts.join("+");
                        let target_id = CAPTURE_HK_ID;
                        CAPTURE_HK_ID = 0;
                        CAPTURE_HK_PREV = None;
                        CAPTURE_MOD_PENDING = 0;
                        let _ = KillTimer(hwnd, 99);
                        set_ctrl_text(hwnd, target_id, &combo);
                        apply_and_save_settings(hwnd, false);
                        if let Ok(save_btn) = GetDlgItem(hwnd, IDC_BTN_SAVE) {
                            let _ = SetFocus(save_btn);
                        }
                        matched_regular = true;
                        break;
                    }
                }
            }
            // Allow binding standalone Shift / Ctrl / Alt when released without another key
            if !matched_regular {
                if shift && !ctrl && !alt {
                    CAPTURE_MOD_PENDING = VK_SHIFT.0 as i32;
                } else if ctrl && !shift && !alt {
                    CAPTURE_MOD_PENDING = VK_CONTROL.0 as i32;
                } else if alt && !ctrl && !shift {
                    CAPTURE_MOD_PENDING = VK_MENU.0 as i32;
                } else if CAPTURE_MOD_PENDING != 0 && !shift && !ctrl && !alt {
                    let name = match CAPTURE_MOD_PENDING {
                        x if x == VK_SHIFT.0 as i32 => "Shift",
                        x if x == VK_CONTROL.0 as i32 => "Ctrl",
                        _ => "Alt",
                    };
                    let target_id = CAPTURE_HK_ID;
                    CAPTURE_HK_ID = 0;
                    CAPTURE_HK_PREV = None;
                    CAPTURE_MOD_PENDING = 0;
                    let _ = KillTimer(hwnd, 99);
                    set_ctrl_text(hwnd, target_id, name);
                    apply_and_save_settings(hwnd, false);
                    if let Ok(save_btn) = GetDlgItem(hwnd, IDC_BTN_SAVE) {
                        let _ = SetFocus(save_btn);
                    }
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as i32;
            let notif = ((wp.0 >> 16) & 0xFFFF) as u32;
            if is_hotkey_edit_id(id) {
                if notif == EN_SETFOCUS {
                    if CAPTURE_HK_ID != id {
                        cancel_hotkey_capture(hwnd);
                        let prev = read_ctrl_text(hwnd, id);
                        if prev != capture_text {
                            CAPTURE_HK_PREV = Some(prev);
                        }
                        CAPTURE_HK_ID = id;
                        set_ctrl_text(hwnd, id, capture_text);
                        SetTimer(hwnd, 99, 30, None);
                    }
                    return LRESULT(0);
                } else if notif == EN_KILLFOCUS && CAPTURE_HK_ID == id {
                    cancel_hotkey_capture(hwnd);
                    return LRESULT(0);
                }
            }
            match id {
                IDC_BTN_SET_TIMER => {
                    let txt = read_ctrl_text(hwnd, IDC_MANUAL_TIMER);
                    let rem_opt: Option<f64> = if let Some((m_s, s_s)) = txt.split_once(':') {
                        match (m_s.trim().parse::<f64>(), s_s.trim().parse::<f64>()) {
                            (Ok(m), Ok(s)) => Some((m * 60.0 + s).clamp(0.0, CYCLE_SECONDS)),
                            _ => None,
                        }
                    } else {
                        txt.trim().parse::<f64>().ok().map(|v| {
                            if v <= 15.0 {
                                (v * 60.0).clamp(0.0, CYCLE_SECONDS)
                            } else {
                                v.clamp(0.0, CYCLE_SECONDS)
                            }
                        })
                    };
                    if let Some(rem) = rem_opt {
                        if let Some(ref s) = GLOBAL_STATE {
                            let mut st = s.lock().unwrap();
                            let elapsed = (CYCLE_SECONDS - rem).clamp(0.0, CYCLE_SECONDS);
                            st.cycle_start = Some(Instant::now() - Duration::from_secs_f64(elapsed));
                            st.timer_running = true;
                            st.alert_2m_sent = rem <= 120.0;
                            st.alert_30s_sent = rem <= 30.0;
                            let r_i = rem.round() as i32;
                            st.flash("TIMER USTAW.", 1.6);
                            println!("[UI] Manual timer set -> {:02}:{:02}", r_i / 60, r_i % 60);
                        }
                    }
                }
                IDC_BTN_SET_PTS => {
                    let b_opt = read_ctrl_text(hwnd, IDC_MANUAL_BASE).parse::<i32>().ok();
                    let t_opt = read_ctrl_text(hwnd, IDC_MANUAL_TOTAL).parse::<i32>().ok();
                    if let (Some(b), Some(t)) = (b_opt, t_opt) {
                        if let Some(ref s) = GLOBAL_STATE {
                            let mut st = s.lock().unwrap();
                            st.baseline_score = Some(b.max(0));
                            st.total_score = Some(t.max(0));
                            let earned = (t.max(0) - b.max(0)).max(0);
                            st.alert_600_sent = earned >= st.cfg.target_points;
                            st.flash("PKT USTAW.", 1.6);
                            println!("[UI] Manual score set -> base={}, total={}, earned={}", b.max(0), t.max(0), earned);
                        }
                    }
                }
                IDC_BTN_TEST_SND => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let cfg = s.lock().unwrap().cfg.clone();
                        play_alert_sound(&cfg, 1000, true);
                    }
                }
                IDC_BTN_SAVE => {
                    apply_and_save_settings(hwnd, true);
                    println!("[CFG] Saved settings & hotkeys from UI");
                    let _ = DestroyWindow(hwnd);
                }
                IDC_BTN_CANCEL => {
                    let _ = DestroyWindow(hwnd);
                }
                IDC_CHK_EVENT | IDC_CHK_SOUND | IDC_CHK_MINIMAP | IDC_CHK_CSV | IDC_CHK_BOMB
                | IDC_CHK_MAP_HOLD_LIVE => {
                    apply_and_save_settings(hwnd, false);
                }
                IDC_ERA | IDC_BASE_COUNT | IDC_LANGUAGE if notif == 1 /* CBN_SELCHANGE */ => {
                    apply_and_save_settings(hwnd, false);
                }
                _ => {
                    if notif == 0x0300 /* EN_CHANGE */
                        && !is_hotkey_edit_id(id)
                        && id != IDC_MANUAL_TIMER
                        && id != IDC_MANUAL_BASE
                        && id != IDC_MANUAL_TOTAL
                    {
                        apply_and_save_settings(hwnd, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            apply_and_save_settings(hwnd, false);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SETTINGS_READY = false;
            SETTINGS_HWND = HWND(std::ptr::null_mut());
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ---------------------------------------------------------------------------
// Native Win32 Overlays (Timer/Event + Mini-map Snapshot)
// ---------------------------------------------------------------------------

unsafe fn update_minimap_window(wt_focused: bool) {
    if MINIMAP_HWND.0.is_null() {
        return;
    }
    let Some(ref st_arc) = GLOBAL_STATE else {
        return;
    };
    let (enabled, size, opacity, zoom, version, has_src) = {
        let st = st_arc.lock().unwrap();
        (
            st.cfg.minimap_enabled,
            st.cfg.minimap_size,
            st.cfg.minimap_opacity,
            st.cfg.minimap_zoom.clamp(100, 300),
            st.minimap_version,
            st.minimap_src.is_some(),
        )
    };

    if !wt_focused || !enabled || !has_src {
        let _ = ShowWindow(MINIMAP_HWND, SW_HIDE);
        return;
    }

    let need_rebuild = version != LAST_MINIMAP_VER || size != LAST_MINIMAP_SIZE;
    if need_rebuild {
        let resized = {
            let st = st_arc.lock().unwrap();
            st.minimap_src.as_ref().map(|img| {
                if zoom > 100 {
                    let frac = 100.0 / (zoom as f32);
                    let cw = ((img.width as f32) * frac).round() as usize;
                    let ch = ((img.height as f32) * frac).round() as usize;
                    let cx1 = img.width.saturating_sub(cw) / 2;
                    let cy1 = img.height.saturating_sub(ch) / 2;
                    img.crop(cx1, cy1, cx1 + cw, cy1 + ch)
                        .resize_bilinear(size as usize, size as usize)
                } else {
                    img.resize_bilinear(size as usize, size as usize)
                }
            })
        };
        if let Some(r) = resized {
            MINIMAP_CACHE = Some(r);
        }
        LAST_MINIMAP_VER = version;
    }

    let sw = GetSystemMetrics(SM_CXSCREEN);
    let sh = GetSystemMetrics(SM_CYSCREEN);
    if size != LAST_MINIMAP_SIZE || need_rebuild {
        let _ = SetWindowPos(
            MINIMAP_HWND,
            HWND_TOPMOST,
            sw - size,
            sh - OVERLAY_H - size - 2,
            size,
            size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        LAST_MINIMAP_SIZE = size;
    }

    if opacity != LAST_MINIMAP_OPACITY || need_rebuild {
        let _ = SetLayeredWindowAttributes(MINIMAP_HWND, COLORREF(0), opacity, LWA_ALPHA);
        LAST_MINIMAP_OPACITY = opacity;
    }

    let _ = SetWindowPos(
        MINIMAP_HWND,
        HWND_TOPMOST,
        sw - size,
        sh - OVERLAY_H - size - 2,
        size,
        size,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    if need_rebuild {
        let _ = InvalidateRect(MINIMAP_HWND, None, false);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_OPEN_SETTINGS => {
            open_settings_window();
            LRESULT(0)
        }
        WM_TRAYICON => {
            let ev = lp.0 as u32;
            if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            } else if ev == WM_LBUTTONDBLCLK {
                open_settings_window();
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wp.0 & 0xFFFF {
                x if x == IDM_SETTINGS => open_settings_window(),
                x if x == IDM_CAPTURE_MAP => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let st_clone = Arc::clone(s);
                        thread::spawn(move || capture_minimap_snapshot(&st_clone, false, false));
                    }
                }
                x if x == IDM_TOGGLE_MAP => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let mut st = s.lock().unwrap();
                        st.cfg.minimap_enabled = !st.cfg.minimap_enabled;
                        save_config(&st.cfg);
                    }
                }
                x if x == IDM_PAUSE_MAP => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let mut st = s.lock().unwrap();
                        st.cfg.minimap_paused = !st.cfg.minimap_paused;
                        let p = st.cfg.minimap_paused;
                        st.flash(if p { "MAPA PAUZA" } else { "MAPA LIVE" }, 1.6);
                        save_config(&st.cfg);
                        println!("[MAP] pause -> {}", if p { "ON" } else { "OFF" });
                    }
                }
                x if x == IDM_RESET_TIMER => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let mut st = s.lock().unwrap();
                        st.log_current_if_meaningful("manual_reset");
                        st.reset_cycle(true, "RESET 15:00");
                    }
                }
                x if x == IDM_TOGGLE_SOUND => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let mut st = s.lock().unwrap();
                        st.cfg.sound_enabled = !st.cfg.sound_enabled;
                        save_config(&st.cfg);
                    }
                }
                x if x == IDM_TOGGLE_BOMB => {
                    if let Some(ref s) = GLOBAL_STATE {
                        let mut st = s.lock().unwrap();
                        st.cfg.bomb_enabled = !st.cfg.bomb_enabled;
                        let on = st.cfg.bomb_enabled;
                        st.flash(if on { "BOMBY ON" } else { "BOMBY OFF" }, 1.6);
                        save_config(&st.cfg);
                        println!("[BOMB] toggled from tray -> {}", if on { "ON" } else { "OFF" });
                    }
                }
                x if x == IDM_OPEN_CSV => {
                    let p = csv_path();
                    if p.exists() {
                        let _ = ShellExecuteW(
                            hwnd,
                            &HSTRING::from("open"),
                            &HSTRING::from(p.to_string_lossy().to_string()),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            SW_SHOW,
                        );
                    }
                }
                x if x == IDM_EXIT => {
                    if let Some(ref s) = GLOBAL_STATE {
                        s.lock().unwrap().running = false;
                    }
                    PostQuitMessage(0);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if let Some(ref st) = GLOBAL_STATE {
                if !st.lock().unwrap().running {
                    PostQuitMessage(0);
                    return LRESULT(0);
                }
            }
            let wt_fg = is_wt_foreground();
            if wt_fg {
                let sw = GetSystemMetrics(SM_CXSCREEN);
                let sh = GetSystemMetrics(SM_CYSCREEN);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    sw - OVERLAY_W,
                    sh - OVERLAY_H,
                    OVERLAY_W,
                    OVERLAY_H,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = InvalidateRect(hwnd, None, true);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            update_minimap_window(wt_fg);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let hdc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
            let bg_brush: HBRUSH = CreateSolidBrush(TRANS_COLORREF);
            let full_rc = RECT {
                left: 0,
                top: 0,
                right: OVERLAY_W,
                bottom: OVERLAY_H,
            };
            FillRect(hdc, &full_rc, bg_brush);
            let _ = DeleteObject(HGDIOBJ(bg_brush.0));

            let (plane_line, top_line, top_color, main_line, main_color) =
                if let Some(ref st) = GLOBAL_STATE {
                    let s = st.lock().unwrap();
                    let (tl, tc, ml, mc) = s.display_lines();
                    (s.plane_line(), tl, tc, ml, mc)
                } else {
                    (
                        None,
                        None,
                        COLORREF(0x00FFCC66),
                        "15:00".to_string(),
                        COLORREF(0x0000FF00),
                    )
                };

            let font_name = HSTRING::from("Arial");
            SetBkMode(hdc, TRANSPARENT);
            let flags = DT_RIGHT | DT_BOTTOM | DT_SINGLELINE | DT_NOCLIP;

            if let Some(pl) = plane_line {
                let hfont_pl = CreateFontW(
                    -13,
                    0,
                    0,
                    0,
                    FW_BOLD.0 as i32,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    &font_name,
                );
                let old_f = SelectObject(hdc, HGDIOBJ(hfont_pl.0));
                let mut wide: Vec<u16> = pl.encode_utf16().collect();
                SetTextColor(hdc, COLORREF(0x00000000));
                for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let mut orc = RECT {
                        left: dx,
                        top: dy,
                        right: OVERLAY_W - 1 + dx,
                        bottom: 20 + dy,
                    };
                    DrawTextW(hdc, &mut wide, &mut orc, flags);
                }
                SetTextColor(hdc, COLORREF(0x00FFFFFF));
                let mut prc = RECT {
                    left: 0,
                    top: 0,
                    right: OVERLAY_W - 1,
                    bottom: 20,
                };
                DrawTextW(hdc, &mut wide, &mut prc, flags);
                SelectObject(hdc, old_f);
                let _ = DeleteObject(HGDIOBJ(hfont_pl.0));
            }

            if let Some(tl) = top_line {
                let hfont_sm = CreateFontW(
                    -14,
                    0,
                    0,
                    0,
                    FW_BOLD.0 as i32,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    &font_name,
                );
                let old_f = SelectObject(hdc, HGDIOBJ(hfont_sm.0));
                let mut wide: Vec<u16> = tl.encode_utf16().collect();
                SetTextColor(hdc, COLORREF(0x00000000));
                for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let mut orc = RECT {
                        left: dx,
                        top: 20 + dy,
                        right: OVERLAY_W - 1 + dx,
                        bottom: 42 + dy,
                    };
                    DrawTextW(hdc, &mut wide, &mut orc, flags);
                }
                SetTextColor(hdc, top_color);
                let mut trc = RECT {
                    left: 0,
                    top: 20,
                    right: OVERLAY_W - 1,
                    bottom: 42,
                };
                DrawTextW(hdc, &mut wide, &mut trc, flags);
                SelectObject(hdc, old_f);
                let _ = DeleteObject(HGDIOBJ(hfont_sm.0));
            }

            let hfont = CreateFontW(
                -19,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                &font_name,
            );
            let old_font = SelectObject(hdc, HGDIOBJ(hfont.0));
            let mut wide: Vec<u16> = main_line.encode_utf16().collect();

            SetTextColor(hdc, COLORREF(0x00000000));
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let mut orc = RECT {
                    left: dx,
                    top: 42 + dy,
                    right: OVERLAY_W - 1 + dx,
                    bottom: OVERLAY_H - 1 + dy,
                };
                DrawTextW(hdc, &mut wide, &mut orc, flags);
            }
            SetTextColor(hdc, main_color);
            let mut mrc = RECT {
                left: 0,
                top: 42,
                right: OVERLAY_W - 1,
                bottom: OVERLAY_H - 1,
            };
            DrawTextW(hdc, &mut wide, &mut mrc, flags);

            SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ(hfont.0));
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_tray_icon(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn minimap_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let hdc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
            if let Some(ref img) = MINIMAP_CACHE {
                let bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: img.width as i32,
                        biHeight: -(img.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    img.width as i32,
                    img.height as i32,
                    0,
                    0,
                    img.width as i32,
                    img.height as i32,
                    Some(img.data.as_ptr() as *const _),
                    &bi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDPIAware();
    }

    let args: Vec<String> = std::env::args().collect();
    let mut debug = false;
    let mut cli_nick: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--debug" => debug = true,
            "--nick" if i + 1 < args.len() => {
                cli_nick = Some(args[i + 1].clone());
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "wt-sim-buddy v{}\n  --debug        verbose OCR logs\n  --nick <NICK>  save/override WT nickname\n\nHotkeys:\n  Tab            read scoreboard score\n  Delete         reset 15:00 & baseline\n  Shift+Delete   baseline = 0\n  Alt+Delete     exit\n  M              capture mini-map snapshot\n  Insert         toggle mini-map visibility\n  End            cycle plane era (I-IV/V/VI/VII-IX)\n  PgUp/PgDn      mini-map size +/-40px\n  Ctrl+PgUp/PgDn mini-map opacity +/-25\n  NumpadAdd      drop bomb sequence (when enabled)\n  NumpadSub      toggle bomb macro ON/OFF\n  Tray icon      settings / menu (double-click or right-click)",
                    VERSION
                );
                return;
            }
            _ => {}
        }
        i += 1;
    }

    println!("=== WT Sim Buddy v{} (Native Win32 + Windows.Media.Ocr) ===", VERSION);
    let cfg = load_or_prompt_config(cli_nick);
    update_lang_flag(&cfg.language);
    let nick = cfg.nick.clone();
    let state = Arc::new(Mutex::new(TrackerState::new(cfg)));
    unsafe {
        GLOBAL_STATE = Some(Arc::clone(&state));
    }

    start_worker(Arc::clone(&state), nick, debug);
    spawn_db_update_check();

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let ex_style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;

        let map_class = HSTRING::from("WTSimTrackerRsMinimap");
        let mwc = WNDCLASSW {
            lpfnWndProc: Some(minimap_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(map_class.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&mwc);

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let init_sz = state.lock().unwrap().cfg.minimap_size;
        MINIMAP_HWND = CreateWindowExW(
            ex_style,
            &map_class,
            &HSTRING::from("WT Sim Minimap"),
            WS_POPUP,
            sw - init_sz,
            sh - OVERLAY_H - init_sz - 2,
            init_sz,
            init_sz,
            None,
            None,
            hinst,
            None,
        )
        .unwrap();
        let _ = ShowWindow(MINIMAP_HWND, SW_HIDE);

        let class_name = HSTRING::from("WTSimTrackerRsOverlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            ex_style,
            &class_name,
            &HSTRING::from("WT Sim Buddy"),
            WS_POPUP,
            sw - OVERLAY_W,
            sh - OVERLAY_H,
            OVERLAY_W,
            OVERLAY_H,
            None,
            None,
            hinst,
            None,
        )
        .unwrap();
        MAIN_HWND = hwnd;

        let _ = SetLayeredWindowAttributes(hwnd, TRANS_COLORREF, 0, LWA_COLORKEY);
        let _ = ShowWindow(hwnd, SW_HIDE);
        add_tray_icon(hwnd);
        let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook_proc), hinst, 0).ok();
        SetTimer(hwnd, 1, 200, None);

        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    if let Some(h) = kb_hook {
                        let _ = UnhookWindowsHookEx(h);
                    }
                    remove_tray_icon(hwnd);
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !state.lock().unwrap().running {
                if let Some(h) = kb_hook {
                    let _ = UnhookWindowsHookEx(h);
                }
                remove_tray_icon(hwnd);
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
    }
}
