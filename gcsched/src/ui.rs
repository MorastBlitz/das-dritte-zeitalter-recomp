//! Fenster, Eingabe (Tastatur + Gamepad) und Einstellungsmenü (F1).
//! Das Menü wird als Overlay in den Bildpuffer gezeichnet (8x8-Schrift), die Einstellungen liegen in `settings.ini`.

use font8x8::{UnicodeFonts, BASIC_FONTS, LATIN_FONTS};
use gilrs::{Axis, Button, EventType, Gilrs};
use minifb::{Key, KeyRepeat, Scale, ScaleMode, Window, WindowOptions};
use std::sync::atomic::Ordering;

macro_rules! keytab { ($($k:ident),* $(,)?) => { &[$((Key::$k, stringify!($k))),*] }; }
static KEYS: &[(Key, &str)] = keytab!(
    Key0, Key1, Key2, Key3, Key4, Key5, Key6, Key7, Key8, Key9,
    A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    Down, Left, Right, Up, Apostrophe, Backquote, Backslash, Comma, Equal, LeftBracket, Minus, Period, RightBracket,
    Semicolon, Slash, Backspace, Delete, End, Enter, Home, Insert, PageDown, PageUp, Space, Tab,
    LeftShift, RightShift, LeftCtrl, RightCtrl, LeftAlt, RightAlt,
    NumPad0, NumPad1, NumPad2, NumPad3, NumPad4, NumPad5, NumPad6, NumPad7, NumPad8, NumPad9,
    NumPadDot, NumPadSlash, NumPadAsterisk, NumPadMinus, NumPadPlus, NumPadEnter,
);
macro_rules! btntab { ($($k:ident),* $(,)?) => { &[$((Button::$k, stringify!($k))),*] }; }
static BUTTONS: &[(Button, &str)] = btntab!(
    South, East, North, West, C, Z, LeftTrigger, LeftTrigger2, RightTrigger, RightTrigger2,
    Select, Start, Mode, LeftThumb, RightThumb, DPadUp, DPadDown, DPadLeft, DPadRight,
);
fn key_name(k: Key) -> &'static str { KEYS.iter().find(|(x, _)| *x == k).map(|(_, n)| *n).unwrap_or("?") }
fn key_from(s: &str) -> Option<Key> { KEYS.iter().find(|(_, n)| *n == s).map(|(k, _)| *k) }
fn btn_name(b: Button) -> &'static str { BUTTONS.iter().find(|(x, _)| *x == b).map(|(_, n)| *n).unwrap_or("?") }
fn btn_from(s: &str) -> Option<Button> { BUTTONS.iter().find(|(_, n)| *n == s).map(|(b, _)| *b) }

/// (Kennung, Anzeigename, GC-Tastenbit; 0 = Stick-Richtung)
pub const ACTIONS: [(&str, &str, u64); 20] = [
    ("a", "A", 0x0100), ("b", "B", 0x0200), ("x", "X", 0x0400), ("y", "Y", 0x0800), ("start", "Start", 0x1000),
    ("z", "Z", 0x0010), ("l", "L", 0x0040), ("r", "R", 0x0020),
    ("up", "Steuerkreuz hoch", 0x0008), ("down", "Steuerkreuz runter", 0x0004), ("left", "Steuerkreuz links", 0x0001), ("right", "Steuerkreuz rechts", 0x0002),
    ("su", "Stick hoch", 0), ("sd", "Stick runter", 0), ("sl", "Stick links", 0), ("sr", "Stick rechts", 0),
    ("cu", "C-Stick hoch", 0), ("cd", "C-Stick runter", 0), ("cl", "C-Stick links", 0), ("cr", "C-Stick rechts", 0),
];
const NBTN: usize = 12; // die ersten 12 Aktionen sind Tasten (auch auf dem Gamepad belegbar)

#[derive(Clone)]
pub struct Settings {
    pub aspect: u8,   // 0 = 4:3, 1 = 16:9, 2 = Fenster füllen
    pub scale: u8,    // 1 oder 2
    pub deadzone: u8, // Prozent
    pub skip_intro: bool,
    pub stats: bool,
    pub volume: u8,   // Prozent
    pub kb: Vec<Key>,
    pub pad: Vec<Button>,
}

impl Settings {
    pub fn default() -> Settings {
        use Key::*;
        Settings {
            aspect: 0, scale: 1, deadzone: 15, skip_intro: false, stats: false, volume: 100,
            kb: vec![X, Z, S, A, Enter, W, Q, E, I, K, J, L, Up, Down, Left, Right, T, G, F, H],
            pad: vec![Button::South, Button::West, Button::East, Button::North, Button::Start, Button::RightTrigger,
                      Button::LeftTrigger2, Button::RightTrigger2, Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight],
        }
    }
    fn path() -> String { std::env::var("GC_SETTINGS").unwrap_or_else(|_| "settings.ini".into()) }
    pub fn load() -> Settings {
        let mut s = Settings::default();
        if let Ok(t) = std::fs::read_to_string(Self::path()) {
            for l in t.lines() {
                let Some((k, v)) = l.split_once('=') else { continue };
                let (k, v) = (k.trim(), v.trim());
                match k {
                    "aspect" => s.aspect = v.parse().unwrap_or(0).min(2),
                    "scale" => s.scale = v.parse().unwrap_or(1).clamp(1, 2),
                    "skip_intro" => s.skip_intro = v == "1",
                    "stats" => s.stats = v == "1",
                    "volume" => s.volume = v.parse().unwrap_or(100).min(100),
                    "deadzone" => s.deadzone = v.parse().unwrap_or(15).min(50),
                    _ => {
                        if let Some(id) = k.strip_prefix("kb.") { if let (Some(i), Some(key)) = (ACTIONS.iter().position(|a| a.0 == id), key_from(v)) { s.kb[i] = key; } }
                        if let Some(id) = k.strip_prefix("pad.") { if let (Some(i), Some(b)) = (ACTIONS.iter().position(|a| a.0 == id), btn_from(v)) { if i < NBTN { s.pad[i] = b; } } }
                    }
                }
            }
        }
        crate::audio::VOLUME.store(s.volume as u32, std::sync::atomic::Ordering::Relaxed);
        s
    }
    pub fn save(&self) {
        let mut t = format!("aspect={}\nscale={}\ndeadzone={}\nskip_intro={}\nstats={}\nvolume={}\n", self.aspect, self.scale, self.deadzone, self.skip_intro as u8, self.stats as u8, self.volume);
        for (i, a) in ACTIONS.iter().enumerate() {
            t += &format!("kb.{}={}\n", a.0, key_name(self.kb[i]));
            if i < NBTN { t += &format!("pad.{}={}\n", a.0, btn_name(self.pad[i])); }
        }
        let _ = std::fs::write(Self::path(), t);
    }
}

// ---------------------------------------------------------------- Text
fn glyph(c: char) -> [u8; 8] { BASIC_FONTS.get(c).or_else(|| LATIN_FONTS.get(c)).unwrap_or([0; 8]) }
fn text_width(t: &str, sc: usize) -> usize { t.chars().count() * 8 * sc }
fn draw_text(buf: &mut [u32], w: usize, h: usize, x: usize, y: usize, t: &str, col: u32, sc: usize) {
    let mut cx = x;
    for c in t.chars() {
        let g = glyph(c);
        for (ry, row) in g.iter().enumerate() {
            for rx in 0..8 {
                if row >> rx & 1 != 0 {
                    for dy in 0..sc { for dx in 0..sc {
                        let (px, py) = (cx + rx * sc + dx, y + ry * sc + dy);
                        if px < w && py < h { buf[py * w + px] = col; }
                    } }
                }
            }
        }
        cx += 8 * sc;
    }
}
fn fill_rect(buf: &mut [u32], w: usize, h: usize, x: usize, y: usize, rw: usize, rh: usize, col: u32, alpha: u32) {
    for py in y..(y + rh).min(h) { for px in x..(x + rw).min(w) {
        let o = buf[py * w + px];
        let mix = |s: u32, d: u32| (s * alpha + d * (255 - alpha)) / 255;
        buf[py * w + px] = (mix((col >> 16) & 255, (o >> 16) & 255) << 16) | (mix((col >> 8) & 255, (o >> 8) & 255) << 8) | mix(col & 255, o & 255);
    } }
}

// ---------------------------------------------------------------- Menü
#[derive(PartialEq, Clone, Copy)]
enum Page { Main, Display, Keys, Pad, Card }

struct Menu { open: bool, page: Page, cur: usize, capture: bool, msg: String }

enum Nav { None, Up, Down, Left, Right, Ok, Back }

struct Gp { gilrs: Option<Gilrs> }

impl Gp {
    fn name(&self) -> Option<String> {
        self.gilrs.as_ref()?.gamepads().find(|(_, g)| g.is_connected()).map(|(_, g)| g.name().to_string())
    }
}

fn aspect_name(a: u8) -> &'static str { ["4:3", "16:9 (Breitbild)", "Fenster füllen"][a as usize] }

impl Menu {
    fn items(&self, st: &Settings, gp: &Gp) -> (String, Vec<(String, String)>) {
        match self.page {
            Page::Main => ("Einstellungen".into(), vec![
                ("Anzeige, Ton und Start".into(), String::new()), ("Tastaturbelegung".into(), String::new()), ("Controllerbelegung".into(), String::new()),
                ("Speicherkarte sichern / wiederherstellen".into(), String::new()),
                ("Auf Standard zurücksetzen".into(), String::new()), ("Menü schließen".into(), String::new()), ("Spiel beenden".into(), String::new())]),
            Page::Card => {
                let mut v = Vec::new();
                for i in 1..=3 {
                    let f = format!("memcard_slot{}.raw", i);
                    let info = if std::path::Path::new(&f).exists() { "belegt" } else { "leer" };
                    v.push((format!("Sichern in Slot {}", i), info.to_string()));
                }
                for i in 1..=3 { v.push((format!("Wiederherstellen aus Slot {}", i), String::new())); }
                v.push(("Zurück".into(), String::new()));
                ("Speicherkarte".into(), v)
            }
            Page::Display => ("Anzeige, Ton und Start".into(), vec![
                ("Seitenverhältnis".into(), format!("< {} >", aspect_name(st.aspect))),
                ("Fenstergröße".into(), format!("< {}x >", st.scale)),
                ("Intro überspringen".into(), (if st.skip_intro { "< An >" } else { "< Aus >" }).to_string()),
                ("FPS und Auslastung anzeigen (F2)".into(), (if st.stats { "< An >" } else { "< Aus >" }).to_string()),
                ("Lautstärke".into(), format!("< {}% >", st.volume)),
                ("Zurück".into(), String::new())]),
            Page::Keys => {
                let mut v: Vec<(String, String)> = ACTIONS.iter().enumerate().map(|(i, a)| (a.1.to_string(), if self.capture && i == self.cur { "Taste drücken...".into() } else { key_name(st.kb[i]).into() })).collect();
                v.push(("Zurück".into(), String::new()));
                ("Tastaturbelegung".into(), v)
            }
            Page::Pad => {
                let mut v: Vec<(String, String)> = (0..NBTN).map(|i| (ACTIONS[i].1.to_string(), if self.capture && i == self.cur { "Taste drücken...".into() } else { btn_name(st.pad[i]).into() })).collect();
                v.push(("Stick-Totzone".into(), format!("< {}% >", st.deadzone)));
                v.push(("Zurück".into(), String::new()));
                let head = match gp.name() { Some(n) => format!("Controller: {}", n), None => "Controllerbelegung (kein Controller erkannt)".into() };
                (head.chars().take(60).collect::<String>(), v)
            }
        }
    }

    /// Verarbeitet Eingaben; liefert true, wenn das Fenster neu aufgebaut werden muss.
    fn update(&mut self, win: &Window, nav: &Nav, pad_btn: Option<Button>, st: &mut Settings, gp: &Gp) -> bool {
        let n = self.items(st, gp).1.len();
        let mut rebuild = false;
        if self.capture {
            if win.is_key_pressed(Key::Escape, KeyRepeat::No) { self.capture = false; return false; }
            match self.page {
                Page::Keys => {
                    for k in win.get_keys_pressed(KeyRepeat::No) {
                        if KEYS.iter().any(|(x, _)| *x == k) { st.kb[self.cur] = k; st.save(); self.capture = false; break; }
                    }
                }
                Page::Pad => {
                    if let Some(b) = pad_btn { if BUTTONS.iter().any(|(x, _)| *x == b) { st.pad[self.cur] = b; st.save(); self.capture = false; } }
                }
                _ => self.capture = false,
            }
            return false;
        }
        match nav {
            Nav::Up => self.cur = (self.cur + n - 1) % n,
            Nav::Down => self.cur = (self.cur + 1) % n,
            Nav::Back => { if self.page == Page::Main { self.open = false; } else { self.page = Page::Main; self.cur = 0; } }
            Nav::Left | Nav::Right | Nav::Ok => {
                let dir: i32 = if matches!(nav, Nav::Left) { -1 } else { 1 };
                match (self.page, self.cur) {
                    (Page::Main, 0) if matches!(nav, Nav::Ok) => { self.page = Page::Display; self.cur = 0; }
                    (Page::Main, 1) if matches!(nav, Nav::Ok) => { self.page = Page::Keys; self.cur = 0; }
                    (Page::Main, 2) if matches!(nav, Nav::Ok) => { self.page = Page::Pad; self.cur = 0; }
                    (Page::Main, 3) if matches!(nav, Nav::Ok) => { self.page = Page::Card; self.cur = 0; self.msg.clear(); }
                    (Page::Main, 4) if matches!(nav, Nav::Ok) => { let (a, sc, sk, vo) = (st.aspect, st.scale, st.skip_intro, st.volume); *st = Settings::default(); st.aspect = a; st.scale = sc; st.skip_intro = sk; st.volume = vo; st.save(); }
                    (Page::Main, 5) if matches!(nav, Nav::Ok) => self.open = false,
                    (Page::Main, 6) if matches!(nav, Nav::Ok) => std::process::exit(0),
                    (Page::Display, 0) => { st.aspect = ((st.aspect as i32 + dir).rem_euclid(3)) as u8; st.save(); rebuild = true; }
                    (Page::Display, 1) => { st.scale = if st.scale == 1 { 2 } else { 1 }; st.save(); rebuild = true; }
                    (Page::Display, 2) => { st.skip_intro = !st.skip_intro; st.save(); }
                    (Page::Display, 3) => { st.stats = !st.stats; st.save(); }
                    (Page::Display, 4) => { st.volume = (st.volume as i32 + 10 * dir).clamp(0, 100) as u8; st.save(); crate::audio::VOLUME.store(st.volume as u32, std::sync::atomic::Ordering::Relaxed); }
                    (Page::Display, 5) if matches!(nav, Nav::Ok) => { self.page = Page::Main; self.cur = 0; }
                    (Page::Card, i) if i < 6 && matches!(nav, Nav::Ok) => {
                        let src = std::env::var("GC_MEMCARD").unwrap_or_else(|_| "memcard_A.raw".into());
                        let slot = format!("memcard_slot{}.raw", i % 3 + 1);
                        let (from, to) = if i < 3 { (src.clone(), slot) } else { (slot, src.clone()) };
                        self.msg = match std::fs::copy(&from, &to) {
                            Ok(_) if i < 3 => format!("Gesichert in Slot {}.", i + 1),
                            Ok(_) => "Wiederhergestellt - gilt nach Neustart des Spiels.".to_string(),
                            Err(_) => "Fehlgeschlagen (Slot leer?).".to_string(),
                        };
                    }
                    (Page::Card, 6) if matches!(nav, Nav::Ok) => { self.page = Page::Main; self.cur = 3; }
                    (Page::Keys, i) if i < ACTIONS.len() && matches!(nav, Nav::Ok) => self.capture = true,
                    (Page::Keys, i) if i == ACTIONS.len() && matches!(nav, Nav::Ok) => { self.page = Page::Main; self.cur = 1; }
                    (Page::Pad, i) if i < NBTN && matches!(nav, Nav::Ok) => self.capture = true,
                    (Page::Pad, i) if i == NBTN => { st.deadzone = (st.deadzone as i32 + dir * 5).clamp(0, 50) as u8; st.save(); }
                    (Page::Pad, i) if i == NBTN + 1 && matches!(nav, Nav::Ok) => { self.page = Page::Main; self.cur = 2; }
                    _ => {}
                }
            }
            Nav::None => {}
        }
        rebuild
    }

    fn draw(&self, buf: &mut [u32], w: usize, h: usize, st: &Settings, gp: &Gp) {
        let (title, items) = self.items(st, gp);
        let sc = if h >= 700 { 3 } else { 2 };
        let line = 8 * sc + 6;
        let vis = ((h - 40) / line).saturating_sub(4).max(5);
        let total = items.len();
        let first = if self.cur >= vis { self.cur + 1 - vis } else { 0 };
        let shown = total.min(vis);
        let bw = w - 40;
        let bh = (shown + 4) * line + 20;
        let (bx, by) = ((w - bw) / 2, (h.saturating_sub(bh)) / 2);
        fill_rect(buf, w, h, bx, by, bw, bh, 0x000010, 215);
        draw_text(buf, w, h, bx + 14, by + 10, &title, 0xFFD060, sc);
        for (row, idx) in (first..first + shown).enumerate() {
            let (l, v) = &items[idx];
            let y = by + 10 + (row + 2) * line;
            let sel = idx == self.cur;
            if sel { fill_rect(buf, w, h, bx + 8, y - 3, bw - 16, line, 0x3050A0, 200); }
            let col = if sel { 0xFFFFFF } else { 0xB0C0E0 };
            draw_text(buf, w, h, bx + 18, y, l, col, sc);
            if !v.is_empty() { draw_text(buf, w, h, bx + bw - 18 - text_width(v, sc), y, v, if sel { 0xFFE080 } else { 0x90A8D0 }, sc); }
        }
        if !self.msg.is_empty() && self.page == Page::Card { draw_text(buf, w, h, bx + 14, by + bh - 8 * sc - 8 - 22, &self.msg, 0x80FF80, if w < 700 { 1 } else { 2 }); }
        let help = "Pfeile: wählen   Eingabe/A: ändern   Esc/B: zurück   F1: schließen";
        draw_text(buf, w, h, bx + 14, by + bh - 8 * sc - 8, help, 0x8090B0, if w < 700 { 1 } else { 2 });
    }
}

// ---------------------------------------------------------------- Fenster und Eingabe
fn make_window(st: &Settings) -> (Window, usize, usize) {
    let (w, h) = if st.aspect == 1 { (854usize, 480usize) } else { (640, 480) };
    let opts = WindowOptions {
        resize: true,
        scale: if st.scale == 2 { Scale::X2 } else { Scale::X1 },
        scale_mode: if st.aspect == 2 { ScaleMode::Stretch } else { ScaleMode::AspectRatioStretch },
        ..Default::default()
    };
    let mut win = Window::new("The Third Age (Recompiled)", w, h, opts).expect("Fenster");
    win.set_target_fps(0);  // kein eigener Limiter: es wird genau dann gezeichnet, wenn das Spiel ein neues Bild liefert
    (win, w, h)
}

/// 640x480-Spielbild in den Ausgabepuffer (bei 16:9 horizontal gestreckt, bilinear)
fn compose(src: &[u32], out: &mut Vec<u32>, ow: usize, oh: usize) {
    out.resize(ow * oh, 0);
    if ow == 640 { out.copy_from_slice(&src[..640 * 480]); return; }
    for y in 0..oh {
        let row = &src[y * 640..y * 640 + 640];
        for x in 0..ow {
            let fx = (x as f32 + 0.5) * 640.0 / ow as f32 - 0.5;
            let x0 = fx.floor().max(0.0) as usize; let x1 = (x0 + 1).min(639); let t = (fx - x0 as f32).clamp(0.0, 1.0);
            let (a, b) = (row[x0.min(639)], row[x1]);
            let mix = |s: u32| ((((a >> s) & 255) as f32) * (1.0 - t) + (((b >> s) & 255) as f32) * t) as u32;
            out[y * ow + x] = (mix(16) << 16) | (mix(8) << 8) | mix(0);
        }
    }
}

/// Tasten aus GC_SCRIPT, GC_AUTOA und "Intro überspringen" für Eingabeschritt `n` (60 pro Sekunde).
pub(crate) fn script_pad(n: u64, skip_intro: bool) -> u64 {
    let mut b: u64 = 0;
    // Skripteingabe: GC_SCRIPT="Frame:Taste,..." (Tasten: a b x y start up down left right z l r), 6 Frames gedrückt
    {
        use std::sync::OnceLock;
        static SCRIPT: OnceLock<Vec<(u64, u64)>> = OnceLock::new();
        let sc = SCRIPT.get_or_init(|| std::env::var("GC_SCRIPT").ok().map(|v| v.split(',').filter_map(|e| {
            let (f, t) = e.split_once(':')?;
            let bit = match t.trim() { "a" => 0x0100, "b" => 0x0200, "x" => 0x0400, "y" => 0x0800, "start" => 0x1000, "left" => 1, "right" => 2,
                "down" => 4, "up" => 8, "z" => 0x10, "r" => 0x20, "l" => 0x40, _ => return None };
            Some((f.trim().parse().ok()?, bit))
        }).collect()).unwrap_or_default());
        for (f, bit) in sc { if n >= *f && n < *f + 6 { b |= *bit; } }
    }
    if b & 0x40 != 0 { b |= 0xFF << 48; } if b & 0x20 != 0 { b |= 0xFF << 56; }   // Schultertasten auch analog
    if skip_intro && n >= 300 && n < 2400 && n % 40 < 6 { b |= 0x1000; }
    let auto = std::env::var("GC_AUTOA").is_ok();
    if auto && n % 360 >= 200 && n % 360 < 206 { b |= 0x0100; }
    if auto && n % 360 >= 300 && n % 360 < 306 && n > 800 { b |= 0x1000; }
    if auto && n % 720 >= 60 && n % 720 < 66 { b |= 0x0004; }
    b
}

fn compute_pad(win: &Window, st: &Settings, gilrs: &Option<Gilrs>) -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let mut b = script_pad(n, st.skip_intro);
    let k = |i: usize| win.is_key_down(st.kb[i]);
    for i in 0..NBTN { if k(i) { b |= ACTIONS[i].2; } }
    let ax = |neg: bool, pos: bool| -> i32 { if neg { -100 } else if pos { 100 } else { 0 } };
    let mut sx = ax(k(14), k(15)); let mut sy = ax(k(13), k(12));
    let mut cx = ax(k(18), k(19)); let mut cy = ax(k(17), k(16));
    let (mut lv, mut rv) = (if k(6) { 255u64 } else { 0 }, if k(7) { 255u64 } else { 0 });
    // Gamepad
    if let Some(g) = gilrs {
        if let Some((_, gp)) = g.gamepads().find(|(_, g)| g.is_connected()) {
            for i in 0..NBTN { if gp.is_pressed(st.pad[i]) { b |= ACTIONS[i].2; } }
            let dz = st.deadzone as f32 / 100.0;
            let axis = |a: Axis| { let v = gp.value(a); if v.abs() < dz { 0.0 } else { (v.abs() - dz) / (1.0 - dz) * v.signum() } };
            let (lx, ly, rx, ry) = (axis(Axis::LeftStickX), axis(Axis::LeftStickY), axis(Axis::RightStickX), axis(Axis::RightStickY));
            if lx != 0.0 { sx = (lx * 100.0) as i32; }
            if ly != 0.0 { sy = (ly * 100.0) as i32; }
            if rx != 0.0 { cx = (rx * 100.0) as i32; }
            if ry != 0.0 { cy = (ry * 100.0) as i32; }
            if gp.is_pressed(st.pad[6]) { lv = 255; }
            if gp.is_pressed(st.pad[7]) { rv = 255; }
        }
    }
    let c = |v: i32| (128 + v.clamp(-100, 100)) as u64;
    b | (c(sx) << 16) | (c(sy) << 24) | (c(cx) << 32) | (c(cy) << 40) | (lv << 48) | (rv << 56)
}

struct Stats { t0: std::time::Instant, frames0: u64, win0: u32, cpu0: f64, game_fps: f32, win_fps: f32, cpu: f32, ms: f32 }
fn cpu_seconds() -> f64 {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
    ru.ru_utime.tv_sec as f64 + ru.ru_utime.tv_usec as f64 * 1e-6 + ru.ru_stime.tv_sec as f64 + ru.ru_stime.tv_usec as f64 * 1e-6
}
impl Stats {
    fn new() -> Stats { Stats { t0: std::time::Instant::now(), frames0: 0, win0: 0, cpu0: cpu_seconds(), game_fps: 0.0, win_fps: 0.0, cpu: 0.0, ms: 0.0 } }
    fn update(&mut self, win_frames: u32) {
        let dt = self.t0.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let gf = crate::GAME_FRAMES.load(Ordering::Relaxed);
            self.game_fps = ((gf - self.frames0) as f64 / dt) as f32;
            self.win_fps = ((win_frames - self.win0) as f64 / dt) as f32;
            let c = cpu_seconds();
            self.cpu = ((c - self.cpu0) / dt * 100.0) as f32;
            self.ms = if self.game_fps > 0.0 { 1000.0 / self.game_fps } else { 0.0 };
            if crate::gx_flag("GC_FPSLOG") { eprintln!("[FPS] frame={} game={:.1} cpu={:.0}% win={:.0}", gf, self.game_fps, self.cpu, self.win_fps); }
            self.t0 = std::time::Instant::now(); self.frames0 = gf; self.win0 = win_frames; self.cpu0 = c;
        }
    }
    fn draw(&self, buf: &mut [u32], w: usize, h: usize) {
        let t1 = format!("FPS {:.0}  ({:.1} ms)", self.game_fps, self.ms);
        let t2 = format!("CPU {:.0}%  Fenster {:.0} Hz", self.cpu, self.win_fps);
        let bw = text_width(&t1.clone(), 1).max(text_width(&t2, 1)) + 12;
        fill_rect(buf, w, h, 4, 4, bw, 30, 0x000000, 170);
        let col = if self.game_fps >= 55.0 { 0x80FF80 } else if self.game_fps >= 40.0 { 0xFFE060 } else { 0xFF7070 };
        draw_text(buf, w, h, 10, 9, &t1, col, 1);
        draw_text(buf, w, h, 10, 21, &t2, 0xD0D8F0, 1);
    }
}

pub fn window_loop(done: &dyn Fn() -> bool) {
    let mut st = Settings::load();
    let mut gp = Gp { gilrs: Gilrs::new().ok() };
    let (mut win, mut ow, mut oh) = make_window(&st);
    let mut last: Vec<u32> = vec![0; 640 * 480];
    let mut out: Vec<u32> = Vec::new();
    let mut menu = Menu { open: false, page: Page::Main, cur: 0, capture: false, msg: String::new() };
    let mut hint = 360u32;
    if let Ok(v) = std::env::var("GC_MENU") { menu.open = true; menu.page = match v.as_str() { "1" => Page::Display, "2" => Page::Keys, "3" => Page::Pad, "4" => Page::Card, _ => Page::Main }; }
    let mut frames = 0u32;
    let mut stats = Stats::new();
    while win.is_open() && !done() {
        let mut newf = false;
        if let Some(fr) = crate::FRAME.lock().unwrap().take() { last = fr; newf = true; }
        // Gamepad-Ereignisse
        let mut pad_btn: Option<Button> = None; let mut pad_nav = Nav::None; let mut toggle = false;
        if let Some(g) = gp.gilrs.as_mut() {
            while let Some(ev) = g.next_event() {
                if let EventType::ButtonPressed(b, _) = ev.event {
                    pad_btn = Some(b);
                    match b {
                        Button::DPadUp => pad_nav = Nav::Up, Button::DPadDown => pad_nav = Nav::Down,
                        Button::DPadLeft => pad_nav = Nav::Left, Button::DPadRight => pad_nav = Nav::Right,
                        Button::South => pad_nav = Nav::Ok, Button::East => pad_nav = Nav::Back,
                        Button::Mode => toggle = true,
                        _ => {}
                    }
                }
            }
        }
        if win.is_key_pressed(Key::F1, KeyRepeat::No) { toggle = true; }
        if win.is_key_pressed(Key::F2, KeyRepeat::No) { st.stats = !st.stats; st.save(); }
        stats.update(frames);
        if toggle { menu.open = !menu.open; menu.capture = false; menu.page = Page::Main; menu.cur = 0; }
        let mut rebuild = false;
        if menu.open {
            let nav = if let Nav::None = pad_nav {
                if win.is_key_pressed(Key::Up, KeyRepeat::Yes) { Nav::Up }
                else if win.is_key_pressed(Key::Down, KeyRepeat::Yes) { Nav::Down }
                else if win.is_key_pressed(Key::Left, KeyRepeat::Yes) { Nav::Left }
                else if win.is_key_pressed(Key::Right, KeyRepeat::Yes) { Nav::Right }
                else if win.is_key_pressed(Key::Enter, KeyRepeat::No) { Nav::Ok }
                else if win.is_key_pressed(Key::Escape, KeyRepeat::No) { Nav::Back }
                else { Nav::None }
            } else { pad_nav };
            rebuild = menu.update(&win, &nav, pad_btn, &mut st, &gp);
            crate::PAD.store(0x0000_0000_8080_8080_0000, Ordering::Relaxed);
        } else {
            crate::PAD.store(compute_pad(&win, &st, &gp.gilrs), Ordering::Relaxed);
        }
        if !newf && !menu.open && !rebuild && !out.is_empty() { win.update(); std::thread::sleep(std::time::Duration::from_micros(1000)); continue; }
        compose(&last, &mut out, ow, oh);
        if menu.open { menu.draw(&mut out, ow, oh, &st, &gp); }
        if st.stats { stats.draw(&mut out, ow, oh); }
        if menu.open {} else if hint > 0 { hint -= 1; draw_text(&mut out, ow, oh, 8, oh - 18, "F1: Einstellungen", 0xC0C8E0, 1); }
        frames += 1;
        if frames == 90 { if let Ok(path) = std::env::var("GC_UISHOT") {
            let mut o = format!("P6\n{} {}\n255\n", ow, oh).into_bytes();
            for px in &out { o.push((px >> 16) as u8); o.push((px >> 8) as u8); o.push(*px as u8); }
            let _ = std::fs::write(path, o);
        } }
        win.update_with_buffer(&out, ow, oh).ok(); if newf { crate::pace_tick(1); }
        if !newf { std::thread::sleep(std::time::Duration::from_millis(6)); }
        if rebuild {
            let (w2, a, b) = { let r = make_window(&st); (r.0, r.1, r.2) };
            win = w2; ow = a; oh = b;
        }
    }
}
