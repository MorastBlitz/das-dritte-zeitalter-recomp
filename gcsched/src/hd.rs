//! HD-Texturen: rechnet die Texturen des Spiels mit HDcube (https://github.com/Venomalia/HDcube) auf der Neural Engine 4-fach hoch.
//!
//! Der Renderer meldet Texturen an (`request`) und holt fertige zwischen zwei Bildern ab (`take_ready`). Dazwischen arbeiten zwei Threads:
//! „hd-rechnen“ rechnet und legt das Ergebnis als PNG in `HD-Texturen/` ab, „hd-laden“ liest es von dort und baut die Mipmaps.
//! Weil alles über die Platte läuft, geht beim Beenden höchstens die gerade laufende Textur verloren.
//! Die Idee und die Umwandlung des Modells mit festen Eingabegrößen stammen aus bioforge-reforged (MIT, © 2026 Nick Ringelmann).

use crate::gx::raster::Tex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicU32, AtomicU8, Ordering::Relaxed}, mpsc, Arc, Condvar, Mutex, OnceLock};

/// 0 = aus, 1 = 2x, 2 = 4x. Auf der Platte liegt immer 4x; bei 2x entfällt nur die größte Stufe.
pub static MODE: AtomicU8 = AtomicU8::new(0);
pub const MODES: [&str; 3] = ["Aus", "2x", "4x"];

pub type Level = (u32, u32, Vec<u8>);
/// Fertige Textur mit allen Verkleinerungsstufen, größte zuerst; leer = Datei unbrauchbar, neu anmelden
pub struct Ready { pub key: u64, pub levels: Vec<Level> }

struct Job { key: u64, tex: Arc<Tex> }
struct Shared { dir: PathBuf, disk: Mutex<HashSet<String>>, jobs: Mutex<Vec<Job>>, wake: Condvar, load: Mutex<mpsc::Sender<(u64, String)>>, ready: Mutex<mpsc::Receiver<Ready>> }

const IDLE: u8 = 0; const PREPARING: u8 = 1; const RUNNING: u8 = 2; const NO_MODEL: u8 = 3; const NO_DISK: u8 = 4;
static STATE: AtomicU8 = AtomicU8::new(IDLE);
static PENDING: AtomicU32 = AtomicU32::new(0);

pub fn busy() -> bool { PENDING.load(Relaxed) > 0 }
/// Text für das Menü
pub fn status(mode: u8) -> String {
    let m = MODES[mode as usize]; if mode == 0 { return m.into(); }
    let n = PENDING.load(Relaxed);
    match STATE.load(Relaxed) {
        NO_MODEL => format!("{m} (Modell fehlt)"), NO_DISK => format!("{m} (Speichern fehlgeschlagen)"),
        PREPARING => format!("{m} (wird vorbereitet)"), _ if n > 0 => format!("{m} (noch {n})"), _ => m.into(),
    }
}

/// Gibt es überhaupt ein Modell? Sonst lohnt sich nur, was schon auf der Platte liegt.
fn model_path() -> Option<PathBuf> {
    let res = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("../Resources/HDCube.mlmodelc")));
    std::env::var_os("GC_HDMODEL").map(PathBuf::from).into_iter().chain(res).find(|p| p.is_dir())
}

fn name(t: &Tex, key: u64) -> String { format!("{}x{}_{key:016x}.png", t.w, t.h) }

/// Kennung aus dem Inhalt. Sie steht im Dateinamen: Wer `hash_bytes` ändert, entwertet den Ordner.
pub fn key(t: &Tex) -> u64 { crate::gx::raster::hash_bytes(t.px.as_flattened()) ^ ((t.w as u64) << 32 | t.h as u64) }

/// Lohnt sich das Hochrechnen? Winzige Verläufe, einfarbige Flächen und Schriftfelder bleiben, wie sie sind.
pub fn worth(t: &Tex) -> bool {
    t.still && t.w.min(t.h) >= 32 && t.w * t.h <= 512 * 512 && (0..4).any(|k| { let (lo, hi) = t.px.iter().fold((255, 0), |(l, h), p| (p[k].min(l), p[k].max(h))); hi - lo > 4 })
}

/// Liegt die Textur schon auf der Platte?
pub fn on_disk(t: &Tex, key: u64) -> bool { shared().disk.lock().unwrap().contains(&name(t, key)) }

/// Textur anmelden: von der Platte laden oder erst hochrechnen
pub fn request(t: &Arc<Tex>, key: u64) {
    let s = shared();
    if on_disk(t, key) { let _ = s.load.lock().unwrap().send((key, name(t, key))); return; }
    if matches!(STATE.load(Relaxed), NO_MODEL | NO_DISK) { return; }
    PENDING.fetch_add(1, Relaxed);
    s.jobs.lock().unwrap().push(Job { key, tex: t.clone() }); s.wake.notify_one();
}

pub fn take_ready() -> Option<Ready> { shared().ready.lock().unwrap().try_recv().ok() }

/// Wartende Aufträge verwerfen (Einstellung geändert); was fehlt, meldet der Renderer neu an.
pub fn forget() { let n = { let mut j = shared().jobs.lock().unwrap(); let n = j.len(); j.clear(); n }; PENDING.fetch_sub(n as u32, Relaxed); while take_ready().is_some() {} }

fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(|| {
        let dir = std::env::var_os("GC_HDDIR").map(PathBuf::from).unwrap_or("HD-Texturen".into());
        let (load, load_rx) = mpsc::channel(); let (tx, ready) = mpsc::sync_channel(3);   // wenige auf Vorrat: je bis zu 22 MB
        std::thread::Builder::new().name("hd-laden".into()).spawn(move || loader(load_rx, tx)).unwrap();
        std::thread::Builder::new().name("hd-rechnen".into()).spawn(worker).unwrap();
        Shared { disk: Mutex::new(scan(&dir)), dir, jobs: Default::default(), wake: Condvar::new(), load: Mutex::new(load), ready: Mutex::new(ready) }
    })
}

/// Vorhandene Dateien; Reste eines abgebrochenen Laufs (`.tmp`) werden gelöscht
fn scan(dir: &Path) -> HashSet<String> {
    let mut v = HashSet::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.ends_with(".tmp") { let _ = std::fs::remove_file(e.path()); } else if n.ends_with(".png") { v.insert(n); }
    }
    v
}

extern "C" { fn pthread_set_qos_class_self_np(class: u32, rel: i32) -> i32; }

fn loader(rx: mpsc::Receiver<(u64, String)>, tx: mpsc::SyncSender<Ready>) {
    unsafe { pthread_set_qos_class_self_np(0x15, 0); }
    for (key, name) in rx {
        let s = shared(); let p = s.dir.join(&name);
        let levels = match read_png(&p) {
            Some((w, h, d)) => mipmaps(d, w, h),
            None => { eprintln!("[HD] {} unlesbar, wird neu berechnet", p.display()); let _ = std::fs::remove_file(&p); s.disk.lock().unwrap().remove(&name); vec![] }
        };
        if tx.send(Ready { key, levels }).is_err() { return; }
    }
}

fn worker() {
    unsafe { pthread_set_qos_class_self_np(0x11, 0); }   // „Utility“: das Spiel geht immer vor
    let s = shared(); let mut model = None;
    loop {
        let j = { let mut g = s.jobs.lock().unwrap(); loop { if let Some(j) = g.pop() { break j; } g = s.wake.wait(g).unwrap(); } };   // zuletzt Gesehenes zuerst
        if model.is_none() {
            STATE.store(PREPARING, Relaxed); let t0 = std::time::Instant::now();
            model = model_path().and_then(|p| ml::Model::open(&p));
            match &model {
                Some(_) => { eprintln!("[HD] Modell bereit nach {:.1} s", t0.elapsed().as_secs_f32()); STATE.store(RUNNING, Relaxed); }
                None => { eprintln!("[HD] Modell fehlt oder ist unbrauchbar"); STATE.store(NO_MODEL, Relaxed); forget(); PENDING.fetch_sub(1, Relaxed); return; }
            }
        }
        let m = model.as_ref().unwrap(); let t0 = std::time::Instant::now(); let n = name(&j.tex, j.key);
        if on_disk(&j.tex, j.key) { PENDING.fetch_sub(1, Relaxed); let _ = s.load.lock().unwrap().send((j.key, n)); continue; }   // doppelt angemeldet
        if let Some(px) = upscale(&j.tex, &mut |x, w, h| m.run(x, w, h)) {
            if let Err(e) = write_png(&s.dir, &n, j.tex.w as u32 * 4, j.tex.h as u32 * 4, &px) {
                eprintln!("[HD] {n}: {e}"); STATE.store(NO_DISK, Relaxed); forget(); PENDING.fetch_sub(1, Relaxed); return;
            }
            s.disk.lock().unwrap().insert(n.clone()); let _ = s.load.lock().unwrap().send((j.key, n.clone()));
        }
        PENDING.fetch_sub(1, Relaxed);
        if crate::gx_flag("GC_HDLOG") { eprintln!("[HD] {n} in {} ms, noch {}", t0.elapsed().as_millis(), PENDING.load(Relaxed)); }
    }
}

// ---------------------------------------------------------------- Dateien
fn write_png(dir: &Path, name: &str, w: u32, h: u32, px: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h); e.set_color(png::ColorType::Rgba); e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast); e.set_filter(png::FilterType::Paeth);
        e.write_header()?.write_image_data(px)?;
    }
    let tmp = dir.join(format!("{name}.tmp")); std::fs::write(&tmp, out)?; std::fs::rename(tmp, dir.join(name))   // nie eine halbe Datei unter dem richtigen Namen
}
fn read_png(p: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let mut r = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).ok()?)).read_info().ok()?;
    let mut d = vec![0; r.output_buffer_size()]; let i = r.next_frame(&mut d).ok()?;
    (i.color_type == png::ColorType::Rgba && i.bit_depth == png::BitDepth::Eight && i.width.max(i.height) <= 4096).then_some((i.width, i.height, d))
}

/// Alle Verkleinerungsstufen, Farbe nach Deckkraft gewichtet. Harte Ausschnitte (Laub) bleiben hart und behalten auf jeder Stufe
/// ihren Deckungsanteil, sonst quellen sie in der Ferne auf.
pub fn mipmaps(data: Vec<u8>, w: u32, h: u32) -> Vec<Level> {
    let cut = data.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255) && data.chunks_exact(4).any(|p| p[3] == 0) && data.chunks_exact(4).any(|p| p[0].abs_diff(p[3]) > 5);
    let share = data.chunks_exact(4).filter(|p| p[3] > 127).count() as f64 / (w * h) as f64;
    let mut v = vec![]; let (mut d, mut cw, mut ch) = (data, w, h);
    loop {
        let last = cw == 1 && ch == 1; let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1)); let mut o = vec![0u8; (nw * nh * 4) as usize];
        if !last { for y in 0..nh { for x in 0..nw {
            let (mut c, mut plain, mut a) = ([0u32; 3], [0u32; 3], 0u32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = (((2 * y + dy).min(ch - 1) * cw + (2 * x + dx).min(cw - 1)) * 4) as usize; let al = d[i + 3] as u32; a += al;
                for k in 0..3 { c[k] += d[i + k] as u32 * al; plain[k] += d[i + k] as u32; }
            }
            let i = ((y * nw + x) * 4) as usize;
            for k in 0..3 { o[i + k] = if a > 0 { ((c[k] + a / 2) / a) as u8 } else { ((plain[k] + 2) / 4) as u8 }; }
            o[i + 3] = ((a + 2) / 4) as u8;
        } } }
        if cut && !v.is_empty() {
            let mut hist = [0u32; 256]; for p in d.chunks_exact(4) { hist[p[3] as usize] += 1; }
            let want = share * (cw * ch) as f64; let (mut n, mut th) = (0u32, 256usize);
            while th > 1 && (n as f64) < want { let m = n + hist[th - 1]; if m as f64 - want > want - n as f64 { break; } th -= 1; n = m; }   // die nähere von beiden Seiten
            for p in d.chunks_exact_mut(4) { p[3] = if p[3] as usize >= th { 255 } else { 0 }; }
        }
        v.push((cw, ch, d)); if last { return v; }
        d = o; cw = nw; ch = nh;
    }
}

// ---------------------------------------------------------------- Hochrechnen
const PAD: usize = 16;                          // Umgebung, die das Modell um jede Kachel sieht
const SIZES: [usize; 3] = [96, 160, 288];       // Eingabegrößen des Modells (scripts/hd_model.py): 64, 128, 256 plus Rand
const TILE: usize = 256;

type Run<'a> = &'a mut dyn FnMut(&[f32], usize, usize) -> Option<Vec<f32>>;

/// 4-fach hochrechnen; Ergebnis RGBA. `run` = Modell: 3 Ebenen Breite x Höhe in 0..1 -> 3 Ebenen in 4-facher Größe
pub fn upscale(t: &Tex, run: Run) -> Option<Vec<u8>> {
    let (w, h) = (t.w, t.h); let f = |v: u8| v as f32 / 255.0;
    let mut rgb: Vec<[f32; 3]> = t.px.iter().map(|p| [f(p[0]), f(p[1]), f(p[2])]).collect();
    let grey = t.px.iter().all(|p| (0..3).all(|k| p[k].abs_diff(p[3]) <= 5));          // I4/I8: Helligkeit ist zugleich Deckkraft
    let (lo, hi) = t.px.iter().fold((255, 0), |(l, h), p| (p[3].min(l), p[3].max(h)));
    let hard = !grey && lo == 0 && hi == 255 && t.px.iter().all(|p| p[3] == 0 || p[3] == 255);
    let wrap = [joins(t, false), joins(t, true)];
    if !grey { bleed(&mut rgb, t); }
    let c = tiles(&rgb, w, h, wrap, run)?;
    let mean = |p: &[f32; 3]| (p[0] + p[1] + p[2]) / 3.0;
    let a: Vec<f32> = if grey { c.iter().map(mean).collect() } else if hi - lo <= 1 { vec![f(hi); c.len()] }
        else { let al: Vec<[f32; 3]> = t.px.iter().map(|p| [f(p[3]); 3]).collect(); tiles(&al, w, h, wrap, run)?.iter().map(mean).collect() };
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    Some(c.iter().zip(&a).flat_map(|(c, &a)| if grey { [q(a); 4] } else { [q(c[0]), q(c[1]), q(c[2]), if hard { if a > 0.5 { 255 } else { 0 } } else { q(a) }] }).collect())
}

/// Passen gegenüberliegende Ränder aneinander (Kacheltextur)? `v` = oben/unten statt links/rechts
fn joins(t: &Tex, v: bool) -> bool {
    let at = |x: usize, y: usize| t.px[y * t.w + x]; let d = |a: [u8; 4], b: [u8; 4]| (0..4).map(|k| a[k].abs_diff(b[k]) as f32).sum::<f32>();
    let (w, h) = (t.w, t.h); let (mut seam, mut inner) = (0.0, 0.0);
    if v { for x in 0..w { seam += d(at(x, 0), at(x, h - 1)); for y in 1..h { inner += d(at(x, y), at(x, y - 1)); } } seam /= w as f32; inner /= (w * (h - 1)) as f32; }
    else { for y in 0..h { seam += d(at(0, y), at(w - 1, y)); for x in 1..w { inner += d(at(x, y), at(x - 1, y)); } } seam /= h as f32; inner /= (h * (w - 1)) as f32; }
    seam <= 2.5 * inner + 0.02 * 255.0 * 4.0
}

/// Farbe in durchsichtige Bereiche ziehen, sonst entstehen dunkle Säume
fn bleed(rgb: &mut [[f32; 3]], t: &Tex) {
    let (w, h) = (t.w, t.h); let mut ok: Vec<bool> = t.px.iter().map(|p| p[3] > 0).collect();
    if !ok.contains(&true) { return; }
    for _ in 0..24 {
        if !ok.contains(&false) { return; }
        let mut new = vec![];
        for y in 0..h { for x in 0..w { if !ok[y * w + x] {
            let (mut s, mut n) = ([0.0; 3], 0.0);
            for i in [y * w + (x + 1) % w, y * w + (x + w - 1) % w, (y + 1) % h * w + x, (y + h - 1) % h * w + x] { if ok[i] { for k in 0..3 { s[k] += rgb[i][k]; } n += 1.0; } }
            if n > 0.0 { new.push((y * w + x, s.map(|v| v / n))); }
        } } }
        for (i, c) in new { rgb[i] = c; ok[i] = true; }
    }
}

/// In Kacheln mit Umgebung zerlegen und wieder zusammensetzen
fn tiles(px: &[[f32; 3]], w: usize, h: usize, wrap: [bool; 2], run: Run) -> Option<Vec<[f32; 3]>> {
    let mut out = vec![[0.0f32; 3]; 16 * w * h]; let (tw, th) = (w.min(TILE), h.min(TILE));
    let size = |n: usize| SIZES.into_iter().find(|s| *s >= n + 2 * PAD); let (iw, ih) = (size(tw)?, size(th)?);
    let src = |i: usize, o: usize, n: usize, wrap: bool| { let p = (o + i) as isize - PAD as isize; if wrap { p.rem_euclid(n as isize) as usize } else { p.clamp(0, n as isize - 1) as usize } };
    for oy in (0..h).step_by(th) { for ox in (0..w).step_by(tw) {
        let mut x = vec![0.0f32; 3 * iw * ih];
        for y in 0..ih { let sy = src(y, oy, h, wrap[1]); for c in 0..iw { let p = px[sy * w + src(c, ox, w, wrap[0])]; for k in 0..3 { x[(k * ih + y) * iw + c] = p[k]; } } }
        let y = run(&x, iw, ih)?; if y.len() != 16 * x.len() { return None; }
        for r in 0..(4 * th).min(4 * (h - oy)) { for c in 0..(4 * tw).min(4 * (w - ox)) { for k in 0..3 {
            out[(4 * oy + r) * 4 * w + 4 * ox + c][k] = y[(k * 4 * ih + 4 * PAD + r) * 4 * iw + 4 * PAD + c].clamp(0.0, 1.0);
        } } }
    } }
    Some(out)
}

// ---------------------------------------------------------------- Core ML
mod ml {
    use objc::{class, msg_send, rc::autoreleasepool, runtime::Object, sel, sel_impl};
    use std::{ffi::CString, os::unix::ffi::OsStrExt, path::Path};
    type Id = *mut Object;
    #[link(name = "CoreML", kind = "framework")] extern "C" {}
    const F16: isize = 0x10010; const F32: isize = 0x10020;

    pub struct Model(Id);
    unsafe fn string(s: &std::ffi::CStr) -> Id { msg_send![class!(NSString), stringWithUTF8String: s.as_ptr()] }
    unsafe fn nums(v: &[usize]) -> Id { let a: Id = msg_send![class!(NSMutableArray), array]; for n in v { let n: Id = msg_send![class!(NSNumber), numberWithInteger: *n as isize]; let _: () = msg_send![a, addObject: n]; } a }
    unsafe fn list(a: Id) -> Vec<usize> { let n: usize = msg_send![a, count]; (0..n).map(|i| { let v: Id = msg_send![a, objectAtIndex: i]; let v: isize = msg_send![v, integerValue]; v as usize }).collect() }
    fn half(h: u16) -> f32 {
        let (s, e, m) = (if h >> 15 != 0 { -1.0 } else { 1.0 }, (h >> 10 & 31) as i32, (h & 1023) as f32);
        s * if e == 0 { m * 2f32.powi(-24) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) }
    }

    impl Model {
        pub fn open(p: &Path) -> Option<Model> {
            let path = CString::new(p.as_os_str().as_bytes()).ok()?;
            autoreleasepool(|| unsafe {
                let url: Id = msg_send![class!(NSURL), fileURLWithPath: string(&path)];
                let cfg: Id = msg_send![class!(MLModelConfiguration), new]; let _: () = msg_send![cfg, autorelease];
                let _: () = msg_send![cfg, setComputeUnits: 3isize];   // CPU und Neural Engine; die GPU bleibt dem Spiel
                let m: Id = msg_send![class!(MLModel), modelWithContentsOfURL: url configuration: cfg error: std::ptr::null_mut::<Id>()];
                if m.is_null() { return None; }
                let _: Id = msg_send![m, retain]; Some(Model(m))
            })
        }
        /// Jeder Aufruf räumt seine Zwischenergebnisse sofort weg, sonst wächst der Speicher mit jeder Textur
        pub fn run(&self, x: &[f32], w: usize, h: usize) -> Option<Vec<f32>> {
            autoreleasepool(|| unsafe {
                let nil = std::ptr::null_mut::<Id>();
                let a: Id = msg_send![class!(MLMultiArray), alloc]; let a: Id = msg_send![a, initWithShape: nums(&[1, 3, h, w]) dataType: F32 error: nil]; if a.is_null() { return None; }
                let _: () = msg_send![a, autorelease];
                let p: *mut f32 = msg_send![a, dataPointer]; std::ptr::copy_nonoverlapping(x.as_ptr(), p, x.len());
                let v: Id = msg_send![class!(MLFeatureValue), featureValueWithMultiArray: a];
                let d: Id = msg_send![class!(NSDictionary), dictionaryWithObject: v forKey: string(c"image")];
                let f: Id = msg_send![class!(MLDictionaryFeatureProvider), alloc]; let f: Id = msg_send![f, initWithDictionary: d error: nil]; if f.is_null() { return None; }
                let _: () = msg_send![f, autorelease];
                let r: Id = msg_send![self.0, predictionFromFeatures: f error: nil]; if r.is_null() { return None; }
                let v: Id = msg_send![r, featureValueForName: string(c"upscaled")]; if v.is_null() { return None; }
                let o: Id = msg_send![v, multiArrayValue]; if o.is_null() { return None; }
                let (sh, st, ty): (Id, Id, isize) = (msg_send![o, shape], msg_send![o, strides], msg_send![o, dataType]);
                let (sh, st) = (list(sh), list(st)); let (ow, oh) = (4 * w, 4 * h); if sh != [1, 3, oh, ow] { return None; }
                let mut y = Vec::with_capacity(3 * ow * oh); let at = |k: usize, r: usize, c: usize| k * st[1] + r * st[2] + c * st[3];
                match ty {
                    F32 => { let q: *const f32 = msg_send![o, dataPointer]; for k in 0..3 { for r in 0..oh { for c in 0..ow { y.push(*q.add(at(k, r, c))); } } } }
                    F16 => { let q: *const u16 = msg_send![o, dataPointer]; for k in 0..3 { for r in 0..oh { for c in 0..ow { y.push(half(*q.add(at(k, r, c)))); } } } }
                    _ => return None,
                }
                Some(y)
            })
        }
    }
    #[test]
    fn half_floats() { for (h, f) in [(0x3C00, 1.0), (0x3800, 0.5), (0xC000, -2.0), (0, 0.0), (0x3555, 0.333_251_95)] { assert_eq!(half(h), f); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tex(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Tex { Tex { w, h, px: (0..w * h).map(|i| f(i % w, i / w)).collect(), still: true } }
    /// Ersatz für das Modell: jeder Bildpunkt wird zu 4 x 4 gleichen
    fn plain(x: &[f32], w: usize, h: usize) -> Option<Vec<f32>> { assert!(SIZES.contains(&w) && SIZES.contains(&h)); Some((0..3 * 16 * w * h).map(|i| { let (k, r) = (i / (16 * w * h), i % (16 * w * h)); x[(k * h + r / (4 * w) / 4) * w + r % (4 * w) / 4] }).collect()) }
    fn tmp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("gcs_hd_{n}_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); d }

    #[test]
    fn tiles_fit_together_for_every_size() {
        for (w, h) in [(32, 32), (64, 128), (256, 128), (512, 256), (512, 512), (40, 36), (320, 200)] {
            let t = tex(w, h, |x, y| [(x * 7) as u8, (y * 5) as u8, (x ^ y) as u8, (x * 3 + y) as u8 | 1]);
            let o = upscale(&t, &mut plain).unwrap(); assert_eq!(o.len(), 64 * w * h);
            for y in 0..4 * h { for x in 0..4 * w { let i = (y * 4 * w + x) * 4; assert_eq!(o[i..i + 4], t.px[y / 4 * w + x / 4], "{w}x{h} bei {x},{y}"); } }
        }
    }
    #[test]
    fn grey_textures_keep_brightness_as_alpha() {
        let t = tex(32, 32, |x, y| [if (x / 4 + y / 4) % 2 == 0 { 0 } else { 200 }; 4]);      // Schrift, Masken: nichts auffüllen
        let o = upscale(&t, &mut plain).unwrap(); assert!(o.chunks_exact(4).all(|p| p == [0; 4] || p == [200; 4]));
    }
    #[test]
    fn hard_edges_get_color_but_stay_transparent() {
        let t = tex(64, 64, |x, _| if x < 32 { [10, 200, 30, 255] } else { [0; 4] });
        let o = upscale(&t, &mut plain).unwrap(); assert_eq!(o[(4 * 40) * 4..][..4], [10, 200, 30, 0]); assert_eq!(o[..4], [10, 200, 30, 255]);
    }
    #[test]
    fn mipmaps_reach_one_pixel_and_keep_coverage() {
        let d: Vec<u8> = (0..256 * 128).flat_map(|i| { let (x, y) = (i % 256, i / 256); [90, 120, 60, if (x + y * 2) % 37 < 9 + x % 5 { 255 } else { 0 }] }).collect();
        let v = mipmaps(d, 256, 128); assert_eq!(v.len(), 9); assert_eq!((v[8].0, v[8].1), (1, 1));
        let share = |l: &Level| l.2.chunks_exact(4).filter(|p| p[3] == 255).count() as f32 / (l.0 * l.1) as f32;
        for l in &v[..5] { assert!((share(l) - share(&v[0])).abs() < 0.08, "{}x{}: {} statt {}", l.0, l.1, share(l), share(&v[0])); assert!(l.2.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255)); }
        assert!(v.iter().all(|l| l.2[..3] == [90, 120, 60]));
    }
    #[test]
    fn soft_alpha_is_averaged() {
        let v = mipmaps([[100, 100, 100, 200], [200, 200, 200, 0]].concat(), 2, 1); assert_eq!(v[1], (1, 1, vec![100, 100, 100, 100]));
    }
    #[test]
    fn only_worthwhile_textures_are_taken() {
        let pat = |x: usize, y: usize| [(x * 9) as u8, y as u8, 0, 255];
        assert!(worth(&tex(64, 64, pat))); assert!(!worth(&tex(16, 64, pat))); assert!(!worth(&tex(64, 64, |_, _| [9; 4]))); assert!(!worth(&tex(1024, 512, pat)));
        let mut t = tex(64, 64, pat); t.still = false; assert!(!worth(&t));
    }
    #[test]
    fn files_survive_and_leftovers_are_removed() {
        let d = tmp("datei"); let px: Vec<u8> = (0..8 * 4 * 4).map(|i| i as u8).collect();
        write_png(&d, "a.png", 8, 4, &px).unwrap(); std::fs::write(d.join("b.png.tmp"), b"halb").unwrap(); std::fs::write(d.join("kaputt.png"), b"kein PNG").unwrap();
        assert_eq!(scan(&d), HashSet::from(["a.png".to_string(), "kaputt.png".into()])); assert!(!d.join("b.png.tmp").exists());
        assert_eq!(read_png(&d.join("a.png")), Some((8, 4, px))); assert_eq!(read_png(&d.join("kaputt.png")), None);
        let _ = std::fs::remove_dir_all(d);
    }
    /// Echtes Modell, nur mit GC_HDMODEL=<HDCube.mlmodelc>
    #[test]
    fn real_model_enlarges_faithfully() {
        let Some(m) = std::env::var_os("GC_HDMODEL").and_then(|p| ml::Model::open(Path::new(&p))) else { eprintln!("GC_HDMODEL nicht gesetzt: übersprungen"); return; };
        let t = tex(64, 64, |x, y| [(128.0 + 90.0 * (x as f32 / 7.0).sin()) as u8, (128.0 + 90.0 * (y as f32 / 9.0).cos()) as u8, 80, 255]);
        let o = upscale(&t, &mut |x, w, h| m.run(x, w, h)).unwrap();
        let mean = (0..64 * 64).map(|i| { let (x, y) = (i % 64, i / 64); let s: u32 = (0..16).map(|j| o[((4 * y + j / 4) * 256 + 4 * x + j % 4) * 4] as u32).sum(); (s as f32 / 16.0 - t.px[i][0] as f32).abs() }).sum::<f32>() / 4096.0;
        assert!(mean < 4.0, "mittlere Abweichung {mean}"); assert!(o.chunks_exact(4).all(|p| p[3] == 255));
    }
}
