//! Software-Rasterizer (erste Stufe): Vertex-Dekodierung, XF-Transformation, Dreiecksfüllung mit
//! Vertexfarbe/Z-Test/Blending in einen 640x528-EFB. Texturen/TEV/Beleuchtung folgen später.

use super::Gx;
use super::gpu::GpuV;
use std::sync::Arc;

pub const EFB_W: usize = 640;
pub const EFB_H: usize = 528;

pub struct Efb {
    pub color: Vec<[f32; 4]>,
    pub depth: Vec<f32>,
}

impl Efb {
    pub fn new() -> Self {
        Efb { color: vec![[0.0, 0.0, 0.0, 1.0]; EFB_W * EFB_H], depth: vec![1.0; EFB_W * EFB_H] }
    }
    pub fn clear(&mut self, c: [f32; 4], z: f32) {
        for p in self.color.iter_mut() { *p = c; }
        for d in self.depth.iter_mut() { *d = z; }
    }
}

#[derive(Clone, Copy, Default)]
struct Vtx { x: f32, y: f32, z: f32, w: f32, c: [f32; 4], tc: [[f32; 2]; 8], z24: f32 }

/// Vertex im Clip-Raum (nach Beleuchtung und Texgen)
pub static DYN_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static STEP_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[derive(Clone, Copy, Default)]
struct PV { clip: [f32; 4], c: [f32; 4], tc: [[f32; 2]; 8] }

fn f32w(v: u32) -> f32 { f32::from_bits(v) }

struct Rd<'a> { d: &'a [u8], p: usize }
impl<'a> Rd<'a> {
    fn u8(&mut self) -> u32 { let v = *self.d.get(self.p).unwrap_or(&0) as u32; self.p += 1; v }
    fn u16(&mut self) -> u32 { (self.u8() << 8) | self.u8() }
    fn u32(&mut self) -> u32 { (self.u16() << 16) | self.u16() }
}

impl Gx {
    #[inline]
    fn ram_ref(&self, addr: u32, n: usize) -> &[u8] {
        static ZEROS: [u8; 64] = [0; 64];
        let off = (addr & 0x01FF_FFFF) as usize;
        if self.ram.is_null() || off + n > self.ram_len { return &ZEROS[..n.min(64)]; }
        unsafe { std::slice::from_raw_parts(self.ram.add(off), n) }
    }

    fn ram_u8(&self, addr: u32, n: usize) -> Vec<u8> {
        let off = (addr & 0x01FF_FFFF) as usize;
        if self.ram.is_null() || off + n > self.ram_len { return vec![0; n]; }
        unsafe { std::slice::from_raw_parts(self.ram.add(off), n).to_vec() }
    }

    fn read_comp(r: &mut Rd, fmt: u32, shift: u32) -> f32 {
        let sc = 1.0 / (1u32 << shift) as f32;
        match fmt {
            0 => r.u8() as f32 * sc,
            1 => (r.u8() as u8 as i8) as f32 * sc,
            2 => r.u16() as f32 * sc,
            3 => (r.u16() as u16 as i16) as f32 * sc,
            _ => f32w(r.u32()),
        }
    }

    fn color_from(r: &mut Rd, fmt: u32) -> [f32; 4] {
        match fmt {
            0 => { let v = r.u16(); [((v >> 11) & 31) as f32 / 31.0, ((v >> 5) & 63) as f32 / 63.0, (v & 31) as f32 / 31.0, 1.0] }
            1 => { let (a, b, c) = (r.u8(), r.u8(), r.u8()); [a as f32 / 255.0, b as f32 / 255.0, c as f32 / 255.0, 1.0] }
            2 => { let (a, b, c, _) = (r.u8(), r.u8(), r.u8(), r.u8()); [a as f32 / 255.0, b as f32 / 255.0, c as f32 / 255.0, 1.0] }
            3 => { let v = r.u16(); [((v >> 12) & 15) as f32 / 15.0, ((v >> 8) & 15) as f32 / 15.0, ((v >> 4) & 15) as f32 / 15.0, (v & 15) as f32 / 15.0] }
            4 => { let v = (r.u8() << 16) | (r.u8() << 8) | r.u8(); [((v >> 18) & 63) as f32 / 63.0, ((v >> 12) & 63) as f32 / 63.0, ((v >> 6) & 63) as f32 / 63.0, (v & 63) as f32 / 63.0] }
            _ => { let (a, b, c, d) = (r.u8(), r.u8(), r.u8(), r.u8()); [a as f32 / 255.0, b as f32 / 255.0, c as f32 / 255.0, d as f32 / 255.0] }
        }
    }

    /// Dekodiert `cnt` Vertices und rastert die Primitive `op` (0x80..0xBF).
    pub(super) fn draw_prim(&mut self, op: u8, cnt: usize, data: &[u8]) { let t0 = std::time::Instant::now(); self.draw_prim_inner(op, cnt, data); super::prof_add(2, t0); }
    fn draw_prim_inner(&mut self, op: u8, cnt: usize, data: &[u8]) {
        static STEPCFG: std::sync::OnceLock<Option<(u64, u64, bool, bool)>> = std::sync::OnceLock::new();
        let cfg = STEPCFG.get_or_init(|| std::env::var("GC_STEPF").ok().map(|v| (v.parse().unwrap_or(u64::MAX), std::env::var("GC_STEPN").ok().and_then(|x| x.parse().ok()).unwrap_or(30), std::env::var("GC_STEPSKIP").is_ok(), std::env::var("GC_STEPAUTO").is_ok())));
        if let Some((f0cfg, step, skipmode, auto)) = *cfg {
            use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
            static IDX: AtomicU32 = AtomicU32::new(0); static LASTF: AtomicU64 = AtomicU64::new(u64::MAX); static START: AtomicU64 = AtomicU64::new(u64::MAX);
            let fr = crate::GAME_FRAMES.load(Relaxed);
            if fr != LASTF.load(Relaxed) {
                let st = START.load(Relaxed);
                if auto && st == u64::MAX && IDX.load(Relaxed) > 5000 { let dl: u64 = std::env::var("GC_STEPDELAY").ok().and_then(|x| x.parse().ok()).unwrap_or(0); START.store(fr + dl, Relaxed); eprintln!("[STEP] Start bei Frame {}", fr + dl); }
                let st = if auto { START.load(Relaxed) } else { f0cfg };
                if st != u64::MAX && LASTF.load(Relaxed) >= st && LASTF.load(Relaxed) < st + 80 { eprintln!("[STEP] frame {} (+{}) draws={}", LASTF.load(Relaxed), LASTF.load(Relaxed) - st, IDX.load(Relaxed)); }
                IDX.store(0, Relaxed); LASTF.store(fr, Relaxed);
                STEP_ON.store(st != u64::MAX && fr >= st && fr < st + 80, Relaxed);
            }
            let st = if auto { START.load(Relaxed) } else { f0cfg };
            if st != u64::MAX && fr >= st && fr < st + 80 { let n = IDX.fetch_add(1, Relaxed) as u64;
                if skipmode { let a = (fr - st) * step; if n >= a && n < a + step { return; } }
                else if n >= (fr - st) * step { return; } } else { IDX.fetch_add(1, Relaxed); }
        }
        let vat = (op & 7) as usize;
        let lo = self.cp[0x50];
        let hi = self.cp[0x60];
        let a = self.cp[0x70 + vat];
        let mut rd = Rd { d: data, p: 0 };
        let idxsize = |m: u32| match m { 2 => 1usize, 3 => 2, _ => 0 };

        // Positionsmatrix: aktuelles Index aus CP 0x30 (Bits 0-5)
        let pmi_default = (self.cp[0x30] & 0x3F) as usize;
        let proj: [f32; 7] = [0, 1, 2, 3, 4, 5, 6].map(|i| f32w(*self.xf.get(0x1020 + i).unwrap_or(&0)));
        let ortho = self.xf.get(0x1026).copied().unwrap_or(0) != 0;
        let vp: [f32; 6] = [0, 1, 2, 3, 4, 5].map(|i| f32w(*self.xf.get(0x101A + i).unwrap_or(&0)));
        let mat0 = self.xf.get(0x100C).copied().unwrap_or(0xFFFF_FFFF);
        let mat_color = [((mat0 >> 24) & 255) as f32 / 255.0, ((mat0 >> 16) & 255) as f32 / 255.0, ((mat0 >> 8) & 255) as f32 / 255.0, (mat0 & 255) as f32 / 255.0];

        // Kanal-/Lichtkonfiguration
        let nchans = self.xf.get(0x1009).copied().unwrap_or(1) & 3;
        let ambr = [self.xf.get(0x100A).copied().unwrap_or(0), self.xf.get(0x100B).copied().unwrap_or(0)];
        let matr = [self.xf.get(0x100C).copied().unwrap_or(0xFFFF_FFFF), self.xf.get(0x100D).copied().unwrap_or(0xFFFF_FFFF)];
        let unpack = |v: u32| [((v >> 24) & 255) as f32 / 255.0, ((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0];
        let ctrl_c = [self.xf.get(0x100E).copied().unwrap_or(1), self.xf.get(0x100F).copied().unwrap_or(1)];
        let ctrl_a = [self.xf.get(0x1010).copied().unwrap_or(1), self.xf.get(0x1011).copied().unwrap_or(1)];
        let ntg = (self.xf.get(0x103F).copied().unwrap_or(0) & 15) as usize;
        let tm0 = self.cp[0x30]; let tm1 = self.cp[0x40];

        let tglog = crate::gx_flag("GC_TGLOG");
        let mut verts: Vec<PV> = Vec::with_capacity(cnt);
        for _ in 0..cnt {
            let mut pmi = pmi_default;
            if lo & 1 != 0 { pmi = rd.u8() as usize & 0x3F; }
            let mut tmi = [0usize; 8];
            for t in 0..8 { tmi[t] = if t < 4 { ((tm0 >> (6 + 6 * t)) & 0x3F) as usize } else { ((tm1 >> (6 * (t - 4))) & 0x3F) as usize }; }
            for t in 0..8 { if lo & (2 << t) != 0 { tmi[t] = rd.u8() as usize & 0x3F; } }
            let mut pos = [0f32; 3];
            let pm = (lo >> 9) & 3;
            if pm != 0 {
                let cntbit = a & 1; let fmt = (a >> 1) & 7; let sh = (a >> 4) & 31;
                let mut sub;
                let mut src: Option<&[u8]> = None;
                if idxsize(pm) > 0 {
                    let idx = if pm == 2 { rd.u8() } else { rd.u16() } as u32;
                    let base = self.cp[0xA0]; let stride = self.cp[0xB0];
                    let fsz = match fmt { 0 | 1 => 1, 2 | 3 => 2, _ => 4 } * (if cntbit != 0 { 3 } else { 2 });
                    src = Some(self.ram_ref(base.wrapping_add(idx * stride), fsz));
                }
                if let Some(s) = &src { sub = Rd { d: s, p: 0 }; } else { sub = Rd { d: data, p: rd.p }; }
                pos[0] = Self::read_comp(&mut sub, fmt, sh);
                pos[1] = Self::read_comp(&mut sub, fmt, sh);
                if cntbit != 0 { pos[2] = Self::read_comp(&mut sub, fmt, sh); }
                if src.is_none() { rd.p = sub.p; }
            }
            // Normale (bei NBT nur die eigentliche Normale)
            let mut nrm = [0f32; 3];
            let nm = (lo >> 11) & 3;
            if nm != 0 {
                let nbt = (a >> 9) & 1 != 0; let comps = if nbt { 9 } else { 3 };
                let nfmt = (a >> 10) & 7;
                let (nsh, nsz) = match nfmt { 1 => (6u32, 1usize), 3 => (14, 2), _ => (0, 4) };
                if idxsize(nm) > 0 {
                    let idx = if nm == 2 { rd.u8() } else { rd.u16() } as u32;
                    let base = self.cp[0xA1]; let stride = self.cp[0xB1];
                    let bytes = self.ram_ref(base.wrapping_add(idx * stride), comps * nsz);
                    let mut sub = Rd { d: &bytes, p: 0 };
                    for k in 0..3 { nrm[k] = Self::read_comp(&mut sub, nfmt, nsh); }
                } else {
                    for k in 0..3 { nrm[k] = Self::read_comp(&mut rd, nfmt, nsh); }
                    rd.p += (comps - 3) * nsz;
                }
            }
            let mut vcol = [[1.0f32; 4]; 2];
            let mut has_vc = [false; 2];
            for ch in 0..2u32 {
                let m = (lo >> (13 + 2 * ch)) & 3;
                if m == 0 { continue; }
                let fmt = (a >> (14 + 4 * ch)) & 7;
                let c;
                if idxsize(m) > 0 {
                    let idx = if m == 2 { rd.u8() } else { rd.u16() } as u32;
                    let base = self.cp[0xA2 + ch as usize]; let stride = self.cp[0xB2 + ch as usize];
                    let bytes = self.ram_ref(base.wrapping_add(idx * stride), 4);
                    let mut s = Rd { d: &bytes, p: 0 };
                    c = Self::color_from(&mut s, fmt);
                } else { c = Self::color_from(&mut rd, fmt); }
                vcol[ch as usize] = c; has_vc[ch as usize] = true;
            }
            // Texturkoordinaten
            let b = self.cp[0x80 + vat]; let cc = self.cp[0x90 + vat];
            let mut raw = [[0f32; 2]; 8];
            for t in 0..8u32 {
                let m = (hi >> (2 * t)) & 3;
                if m == 0 { continue; }
                let (cn, fmt, sh) = match t {
                    0 => ((a >> 21) & 1, (a >> 22) & 7, (a >> 25) & 31),
                    1 => (b & 1, (b >> 1) & 7, (b >> 4) & 31),
                    2 => ((b >> 9) & 1, (b >> 10) & 7, (b >> 13) & 31),
                    3 => ((b >> 18) & 1, (b >> 19) & 7, (b >> 22) & 31),
                    4 => ((b >> 27) & 1, (b >> 28) & 7, (b >> 31) | ((cc & 15) << 1)),
                    5 => ((cc >> 5) & 1, (cc >> 6) & 7, (cc >> 9) & 31),
                    6 => ((cc >> 14) & 1, (cc >> 15) & 7, (cc >> 18) & 31),
                    _ => ((cc >> 23) & 1, (cc >> 24) & 7, (cc >> 27) & 31),
                };
                let n = cn as usize + 1;
                let mut tmp = [0f32; 2];
                if idxsize(m) > 0 {
                    let idx = if m == 2 { rd.u8() } else { rd.u16() } as u32;
                    let base = self.cp[0xA4 + t as usize]; let stride = self.cp[0xB4 + t as usize];
                    let fsz = match fmt { 0 | 1 => 1, 2 | 3 => 2, _ => 4 } * n;
                    let bytes = self.ram_ref(base.wrapping_add(idx * stride), fsz);
                    let mut sub = Rd { d: &bytes, p: 0 };
                    for k in 0..n { tmp[k] = Self::read_comp(&mut sub, fmt, sh); }
                } else {
                    for k in 0..n { tmp[k] = Self::read_comp(&mut rd, fmt, sh); }
                }
                raw[t as usize] = tmp;
            }

            // Transformation: Modell -> Auge
            let mb = pmi * 4;
            let g = |i: usize| f32w(*self.xf.get(mb + i).unwrap_or(&0));
            let ex = g(0) * pos[0] + g(1) * pos[1] + g(2) * pos[2] + g(3);
            let ey = g(4) * pos[0] + g(5) * pos[1] + g(6) * pos[2] + g(7);
            let ez = g(8) * pos[0] + g(9) * pos[1] + g(10) * pos[2] + g(11);
            let (cx, cy, cz, cw) = if ortho {
                (proj[0] * ex + proj[1], proj[2] * ey + proj[3], proj[4] * ez + proj[5], 1.0)
            } else {
                (proj[0] * ex + proj[1] * ez, proj[2] * ey + proj[3] * ez, proj[4] * ez + proj[5], -ez)
            };

            // Normale in den Augenraum (Normalenmatrix 3x3 ab 0x400 + 3*Index)
            let mut en = [0f32; 3];
            if nm != 0 {
                let nb = 0x400 + pmi * 3;
                let h = |i: usize| f32w(*self.xf.get(nb + i).unwrap_or(&0));
                en = [h(0) * nrm[0] + h(1) * nrm[1] + h(2) * nrm[2], h(3) * nrm[0] + h(4) * nrm[1] + h(5) * nrm[2], h(6) * nrm[0] + h(7) * nrm[1] + h(8) * nrm[2]];
                let l = (en[0] * en[0] + en[1] * en[1] + en[2] * en[2]).sqrt();
                if l > 1e-12 { en = [en[0] / l, en[1] / l, en[2] / l]; }
            }
            let ep = [ex, ey, ez];

            // Farbkanäle (Material, Ambient, Beleuchtung)
            let mut col = [1.0f32; 4];
            if nchans > 0 {
                let ch = 0usize;
                let mat = unpack(matr[ch]); let amb = unpack(ambr[ch]);
                let vc = if has_vc[ch] { vcol[ch] } else { mat };
                let mut out = [0f32; 4];
                for part in 0..2 {
                    let ctrl = if part == 0 { ctrl_c[ch] } else { ctrl_a[ch] };
                    let m = if ctrl & 1 != 0 { vc } else { mat };
                    let base = if ctrl & 0x40 != 0 { vc } else { amb };
                    let r: [f32; 4] = if ctrl & 2 == 0 { m } else {
                        let mut acc = base;
                        let mask = ((ctrl >> 2) & 15) | (((ctrl >> 11) & 15) << 4);
                        for n in 0..8usize {
                            if mask & (1 << n) == 0 { continue; }
                            let lb = 0x600 + n * 16;
                            let lf = |i: usize| f32w(*self.xf.get(lb + i).unwrap_or(&0));
                            let lc = unpack(self.xf.get(lb + 3).copied().unwrap_or(0));
                            let lv = [lf(10) - ep[0], lf(11) - ep[1], lf(12) - ep[2]];
                            let d2 = lv[0] * lv[0] + lv[1] * lv[1] + lv[2] * lv[2];
                            let d = d2.sqrt().max(1e-12);
                            let l = [lv[0] / d, lv[1] / d, lv[2] / d];
                            let dot = en[0] * l[0] + en[1] * l[1] + en[2] * l[2];
                            let dif = match (ctrl >> 7) & 3 { 0 => 1.0, 1 => dot, _ => dot.max(0.0) };
                            let mut at = 1.0f32;
                            if ctrl & 0x200 != 0 && ctrl & 0x400 != 0 {
                                let cosv = l[0] * lf(13) + l[1] * lf(14) + l[2] * lf(15);
                                if cosv <= 0.0 { at = 0.0; } else {
                                    let num = (lf(4) + lf(5) * cosv + lf(6) * cosv * cosv).max(0.0);
                                    let den = lf(7) + lf(8) * d + lf(9) * d2;
                                    at = if den.abs() > 1e-12 { num / den } else { 0.0 };
                                }
                            }
                            for k in 0..4 { acc[k] += lc[k] * dif * at; }
                        }
                        [m[0] * acc[0].clamp(0.0, 1.0), m[1] * acc[1].clamp(0.0, 1.0), m[2] * acc[2].clamp(0.0, 1.0), m[3] * acc[3].clamp(0.0, 1.0)]
                    };
                    if part == 0 { out[0] = r[0]; out[1] = r[1]; out[2] = r[2]; } else { out[3] = r[3]; }
                }
                col = out;
            }

            // Texturkoordinatenerzeugung
            let mut tcs = [[0f32; 2]; 8];
            if ntg == 0 { tcs = raw; }
            for t in 0..ntg.min(8) {
                let info = self.xf.get(0x1040 + t).copied().unwrap_or(0);
                if (info >> 4) & 7 != 0 { continue; }
                let row = (info >> 7) & 31;
                let inp: [f32; 4] = match row {
                    0 => [pos[0], pos[1], pos[2], 1.0],
                    1 => [nrm[0], nrm[1], nrm[2], 1.0],
                    2 => [col[0], col[1], 1.0, 1.0],
                    5..=12 => { let r2 = raw[(row - 5) as usize]; [r2[0], r2[1], 1.0, 1.0] }
                    _ => [0.0, 0.0, 1.0, 1.0],
                };
                let mbase = tmi[t] * 4;
                let mf = |i: usize| f32w(*self.xf.get(mbase + i).unwrap_or(&0));
                let dotr = |r: usize| mf(r * 4) * inp[0] + mf(r * 4 + 1) * inp[1] + mf(r * 4 + 2) * inp[2] + mf(r * 4 + 3) * inp[3];
                let projective = (info >> 1) & 1 != 0;
                let mut v = [dotr(0), dotr(1), if projective { dotr(2) } else { 1.0 }];
                if self.xf.get(0x1012).copied().unwrap_or(0) & 1 != 0 {
                    let post = self.xf.get(0x1050 + t).copied().unwrap_or(0);
                    if (post >> 8) & 1 != 0 { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); if l > 1e-12 { v = [v[0] / l, v[1] / l, v[2] / l]; } }
                    let pb = 0x500 + (post & 0x3F) as usize * 4;
                    let pf = |i: usize| f32w(*self.xf.get(pb + i).unwrap_or(&0));
                    let pr = |r: usize| pf(r * 4) * v[0] + pf(r * 4 + 1) * v[1] + pf(r * 4 + 2) * v[2] + pf(r * 4 + 3);
                    v = [pr(0), pr(1), pr(2)];
                }
                if projective || self.xf.get(0x1012).copied().unwrap_or(0) & 1 != 0 { let q = if v[2].abs() > 1e-12 { v[2] } else { 1e-12 }; tcs[t] = [v[0] / q, v[1] / q]; }
                else { tcs[t] = [v[0], v[1]]; }
            }
            if tglog && verts.len() == 0 {
                static TN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let sk: u32 = std::env::var("GC_TGSKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
                let n = TN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if ntg == 0 && n < 2000000 && (n % 5 == 0) {
                    eprintln!("[TG] ntg={} nchans={} pos={:?} raw0={:?} raw1={:?} tcs0={:?} tcs1={:?} lo={:08X} hi={:08X}", ntg, nchans, pos, raw[0], raw[1], tcs[0], tcs[1], lo, hi);
                    for t in 0..ntg.min(4) { let info = self.xf.get(0x1040 + t).copied().unwrap_or(0); let mb = tmi[t] * 4; eprintln!("[TG]  t{} info={:05X} tmi={} m={:?}", t, info, tmi[t], (0..12).map(|i| f32w(self.xf[mb + i])).collect::<Vec<_>>()); }
                }
            }
            verts.push(PV { clip: [cx, cy, cz, cw], c: col, tc: tcs });
        }

        // Primitiv-Zerlegung
        let mut tris: Vec<[usize; 3]> = Vec::new();
        match op & 0xF8 {
            0x80 => { for q in (0..cnt.saturating_sub(3)).step_by(4) { tris.push([q, q + 1, q + 2]); tris.push([q, q + 2, q + 3]); } }
            0x90 => { for t in (0..cnt.saturating_sub(2)).step_by(3) { tris.push([t, t + 1, t + 2]); } }
            0x98 => { for i in 0..cnt.saturating_sub(2) { if i % 2 == 0 { tris.push([i, i + 1, i + 2]); } else { tris.push([i + 1, i, i + 2]); } } }
            0xA0 => { for i in 1..cnt.saturating_sub(1) { tris.push([0, i, i + 1]); } }
            _ => {}
        }
        let zmode = self.bp[0x40];
        let cull = { let c = (self.bp[0x00] >> 14) & 3; if crate::gx_flag("GC_CULLFLIP") && (c == 1 || c == 2) { 3 - c } else { c } };
        let blend = self.bp[0x41];
        if crate::gx_flag("GC_NOSUB") && blend & 1 != 0 && ((blend & 0x800 != 0) || ((blend >> 5) & 7 == 1 && (blend >> 8) & 7 == 1)) { return; }
        let ts = std::time::Instant::now();
        let setup = self.setup_cached();
        super::prof_add(3, ts);
        let mut gv: Vec<GpuV> = Vec::with_capacity(cnt * 2 + 8);
        if crate::gx_flag("GC_FEAT") {
            use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
            static SEEN: AtomicU64 = AtomicU64::new(0);
            let mut f = |bit: u32, name: &str, cond: bool| { if cond && SEEN.fetch_or(1 << bit, Relaxed) & (1 << bit) == 0 { eprintln!("[FEAT] {}", name); } };
            f(0, "Linien/Punkte (op>=A8)", op & 0xF8 >= 0xA8);
            f(1, "Fog aktiv", self.bp[0xF2] & 0xE00000 != 0 || (self.bp[0xEE] >> 21) & 7 != 0);
            f(2, "TEV compare (bias=3)", setup.has_cmp());
            f(3, "Farbkanal 1 genutzt", setup.uses_chan1());
            f(4, "2 Farbkanaele", nchans >= 2);
            f(5, "Blend subtract/logic", blend & 0x800 != 0 || blend & 0x2 != 0);
            f(6, "Texgen nicht regulaer", (0..ntg.min(8)).any(|t| (self.xf.get(0x1040 + t).copied().unwrap_or(0) >> 4) & 7 != 0));
            f(7, "Texgen projektiv", (0..ntg.min(8)).any(|t| (self.xf.get(0x1040 + t).copied().unwrap_or(0) >> 1) & 1 != 0));
            f(8, "Spec-/Spotlicht", (0..2).any(|c| ctrl_c[c] & 2 != 0 && ctrl_c[c] & 0x200 != 0));
            f(9, "Textur-Swap-Tabellen (ksel xr/gb)", (0..8).any(|i| self.bp[0xF6 + i] & 15 != 0 || self.bp[0xF7 + i.min(7)] & 15 != 0) );
            f(10, "Colormask/dst alpha", blend & 0x18 != 0 && false);
            f(11, "Z-Textur", self.bp[0xF4] & 3 != 0);
            f(12, "Alpha-Test aktiv", setup.acomp & 0x3FFFFF != 0x1F_E000 && false);
        }
        if crate::gx_flag("GC_ASPLOG") { static AN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); if AN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 7 == 0 { eprintln!("[ASP] ortho={} p00={} p11={} p13={} vp={:?} ntg={}", ortho, proj[0], proj[2], proj[3], vp, ntg); } }
        if crate::gx_flag("GC_VLOG2") && setup.maps.iter().any(|m| m.dims[0] == 576.0) {
            static VN2: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if VN2.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 100000 {
                eprintln!("[V2] ntg={} op={:02X} lo={:08X} hi={:08X} a={:08X} ortho={} proj={:?} vp={:?} pmi={} xfm={:?}", ntg, op, lo, hi, a, ortho, proj, vp, pmi_default, (0..12).map(|i| f32::from_bits(self.xf[pmi_default * 4 + i])).collect::<Vec<_>>());
                for v in verts.iter().take(4) { eprintln!("[V2]  clip={:?} tc0={:?}", v.clip, v.tc[0]); }
            }
        }
        if DBGV.load(std::sync::atomic::Ordering::Relaxed) && crate::gx_flag("GC_VLOG") {
            static VN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if VN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3 {
                eprintln!("[V] ntg={} op={:02X} lo={:08X} hi={:08X} ortho={} proj={:?} vp={:?}", ntg, op, lo, hi, ortho, proj, vp);
                for t in 0..ntg.min(4) { eprintln!("[V]  tg{} info={:05X} post={:05X}", t, self.xf.get(0x1040 + t).copied().unwrap_or(0), self.xf.get(0x1050 + t).copied().unwrap_or(0)); }
                for v in verts.iter().take(4) { eprintln!("[V]  clip={:?} tc0={:?} tc1={:?} tc2={:?}", v.clip, v.tc[0], v.tc[1], v.tc[2]); }
            }
        }
        let (box_x, box_y) = self.scissor_origin();
        let project = |v: &PV| -> Vtx {
            let w = if v.clip[3].abs() < 1e-8 { 1e-8 } else { v.clip[3] };
            let (nx, ny, nz) = (v.clip[0] / w, v.clip[1] / w, v.clip[2] / w);
            Vtx { x: vp[0] * nx + (vp[3] - box_x), y: vp[1] * ny + (vp[4] - box_y), z: nz, w: v.clip[3], c: v.c, tc: v.tc, z24: (vp[5] + vp[2] * nz).clamp(0.0, 16777215.0) }
        };
        let ntris = tris.len();
        let fast = self.gpu.is_some();
        let pre: Vec<Option<(f32, f32, GpuV)>> = if fast {
            verts.iter().map(|v| {
                let ok = ortho || (v.clip[2] + v.clip[3] >= 0.0 && v.clip[3] > 1e-3);
                if !ok { return None; }
                let p = project(v);
                let w = p.w.max(1e-6);
                Some((p.x, p.y, GpuV { pos: [(p.x / 320.0 - 1.0) * w, (1.0 - p.y / 264.0) * w, (p.z24 / 16777215.0).clamp(0.0, 1.0) * w, w], col: p.c, tc: p.tc }))
            }).collect()
        } else { Vec::new() };
        for t in tris {
            if fast {
                if let (Some(a), Some(b), Some(c)) = (&pre[t[0]], &pre[t[1]], &pre[t[2]]) {
                    let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
                    if area == 0.0 { continue; }
                    let front = area < 0.0;
                    match cull { 1 if front => continue, 2 if !front => continue, 3 => continue, _ => {} }
                    gv.push(a.2); gv.push(b.2); gv.push(c.2);
                    continue;
                }
            }
            let tri = [verts[t[0]], verts[t[1]], verts[t[2]]];
            // Clipping gegen w > eps (vor der Kamera), Ergebnis ist ein Polygon (max. 4 Ecken)
            let eps = 1e-3f32;
            let mut poly = [PV::default(); 5]; let mut np = 0usize;
            if ortho { poly[..3].copy_from_slice(&tri); np = 3; } else {
                for i in 0..3 {
                    let (p, q) = (tri[i], tri[(i + 1) % 3]);
                    // Near-Plane der GX: z_clip >= -w (z_ndc >= -1); zusaetzlich w > eps
                    let (dp, dq) = (p.clip[2] + p.clip[3], q.clip[2] + q.clip[3]);
                    let (pin, qin) = (dp >= 0.0 && p.clip[3] > eps, dq >= 0.0 && q.clip[3] > eps);
                    if pin { poly[np] = p; np += 1; }
                    if pin != qin {
                        let f = if p.clip[3] > eps && q.clip[3] > eps { dp / (dp - dq) } else if (dp >= 0.0 && p.clip[3] > eps) || (dq >= 0.0 && q.clip[3] > eps) { let (a, b) = if pin { (p, q) } else { (q, p) }; let fa = if b.clip[3] <= eps { (eps - a.clip[3]) / (b.clip[3] - a.clip[3]) } else { (a.clip[2] + a.clip[3]) / ((a.clip[2] + a.clip[3]) - (b.clip[2] + b.clip[3])) }; if pin { fa } else { 1.0 - fa } } else { 0.0 };
                        let mut n = p;
                        for k in 0..4 { n.clip[k] = p.clip[k] + f * (q.clip[k] - p.clip[k]); n.c[k] = p.c[k] + f * (q.c[k] - p.c[k]); }
                        for tt in 0..8 { for k in 0..2 { n.tc[tt][k] = p.tc[tt][k] + f * (q.tc[tt][k] - p.tc[tt][k]); } }
                        poly[np] = n; np += 1;
                    }
                }
            }
            if np < 3 { continue; }
            let pv: [Vtx; 5] = std::array::from_fn(|i| if i < np { project(&poly[i]) } else { project(&poly[0]) });
            let pvn = np;
            if self.gpu.is_some() {
                for i in 1..pvn - 1 {
                    let (a, b, c) = (pv[0], pv[i], pv[i + 1]);
                    let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
                    if crate::gx_flag("GC_VLOG2") && op == 0x9F { static K: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); if K.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 6 { eprintln!("[V9F] area={} cull={} blend={:#x} zmode={:#x} col={:?} stages={:?} acomp={:#x}", area, cull, blend, zmode, a.c, setup.stages.iter().map(|s| (s.c, s.a, s.tex_en, s.ras_chan)).collect::<Vec<_>>(), setup.acomp); } }
                    if area == 0.0 { continue; }
                    let front = area < 0.0;
                    match cull { 1 if front => continue, 2 if !front => continue, 3 => continue, _ => {} }
                    for v in [a, b, c] {
                        let w = v.w.max(1e-6);
                        gv.push(GpuV { pos: [(v.x / 320.0 - 1.0) * w, (1.0 - v.y / 264.0) * w, (v.z24 / 16777215.0).clamp(0.0, 1.0) * w, w], col: v.c, tc: v.tc });
                    }
                }
            } else {
                for i in 1..pvn - 1 { self.fill(pv[0], pv[i], pv[i + 1], zmode, cull, blend, &setup); }
            }
        }
        if gv.is_empty() && crate::gx_flag("GC_DROPLOG") && ntris > 0 {
            use std::sync::atomic::{AtomicU32, Ordering::Relaxed}; static DN: AtomicU32 = AtomicU32::new(0);
            if DN.fetch_add(1, Relaxed) < 300 { let w: Vec<f32> = verts.iter().take(3).map(|v| v.clip[3]).collect(); { let m: Vec<f32> = (0..12).map(|i| f32w(*self.xf.get(pmi_default * 4 + i).unwrap_or(&0))).collect(); eprintln!("[DROPM] pmi={} lo={:08X} m={:?} proj={:?}", pmi_default, lo, m, proj); } eprintln!("[DROP] op={:02X} cnt={} tris={} cull={} ortho={} w={:?} clip0={:?}", op, cnt, ntris, cull, ortho, w, verts.first().map(|v| v.clip)); }
        }
        if self.gpu.is_some() && !gv.is_empty() { let tg = std::time::Instant::now(); self.gpu_submit(&setup, zmode, blend, &gv); super::prof_add(4, tg); }
    }

    /// Ursprung der Bildschirmkoordinaten (Scissor-Box-Offset, bp 0x59; Standard 342)
    pub(super) fn scissor_origin(&self) -> (f32, f32) {
        let v = self.bp[0x59];
        if v == 0 { return (342.0, 342.0); }
        (((v & 0x3FF) * 2) as f32, (((v >> 10) & 0x3FF) * 2) as f32)
    }

    /// Prüfsumme einiger Stichproben des RAMs (erkennt Überschreiben einer per GPU kopierten Textur).
    pub(super) fn ram_sig(&self, addr: u32, len: usize) -> u64 {
        if let Some((n, c)) = self.dyn_tex.get(&addr) {
            // Exakt pruefen, solange das Frame-Budget (Bytes) reicht: Textoverlay ja, riesige Videotexturen/Vegetation nicht
            let used = DYN_BYTES.load(std::sync::atomic::Ordering::Relaxed);
            if *n <= 160_000 && used < 3_000_000 { DYN_BYTES.fetch_add(*n as u64, std::sync::atomic::Ordering::Relaxed); c.set(c.get() + 1); return self.ram_slice(addr, *n).map(|d| hash_bytes(d)).unwrap_or(0); }
        }
        let mut h = 0x9E37_79B9_7F4A_7C15u64;
        for off in [0usize, 512, 4096, 16384, 65536] {
            if off + 32 > len.max(32) { break; }
            if let Some(d) = self.ram_slice(addr.wrapping_add(off as u32), 32) { h = (h ^ hash_bytes(d)).wrapping_mul(0x1000_0000_01b3).rotate_left(11); }
        }
        h
    }

    fn gpu_submit(&mut self, su: &Arc<TevSetup>, zmode: u32, blend: u32, gv: &[GpuV]) {
        let mut tex = [0u32; 8]; let mut samp = [0u8; 8];
        for m in 0..8usize {
            let used = su.stages.iter().any(|s| s.tex_en && s.map == m);
            if !used { continue; }
            let map = match su.maps.get(m) { Some(x) => x, None => continue };
            let g = self.gpu.as_mut().unwrap();
            tex[m] = if map.gpu_id != 0 { map.gpu_id } else if let Some(t) = &map.tex { g.texture_for(t) } else { 0 };
            samp[m] = super::gpu::Gpu::sampler_index(map.wrap_s, map.wrap_t, map.linear);
        }
        let (s0, s1) = (self.bp[0x20], self.bp[0x21]);
        let (bx, by) = self.scissor_origin();
        let (sx0, sy0) = (((s0 >> 12) & 0x7FF) as i32 - bx as i32, (s0 & 0x7FF) as i32 - by as i32);
        let (sx1, sy1) = (((s1 >> 12) & 0x7FF) as i32 - bx as i32, (s1 & 0x7FF) as i32 - by as i32);
        let sc = if sx1 >= sx0 && sy1 >= sy0 && sx1 < 4096 {
            let (x0, y0) = (sx0.max(0), sy0.max(0)); let (x1, y1) = (sx1.min(EFB_W as i32 - 1), sy1.min(EFB_H as i32 - 1));
            [x0 as u32, y0 as u32, (x1 - x0 + 1).max(1) as u32, (y1 - y0 + 1).max(1) as u32]
        } else { [0, 0, EFB_W as u32, EFB_H as u32] };
        if crate::gx_flag("GC_SCLOG") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 100000000 {
                let (mut x0, mut y0, mut x1, mut y1) = (1e9f32, 1e9f32, -1e9f32, -1e9f32);
                for v in gv { let w = v.pos[3]; let (x, y) = ((v.pos[0] / w + 1.0) * 320.0, (1.0 - v.pos[1] / w) * 264.0); x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y); }
                let dims: Vec<String> = su.maps.iter().enumerate().filter(|(i, _)| su.stages.iter().any(|s| s.tex_en && s.map == *i)).map(|(_, m)| format!("{}x{}", m.dims[0], m.dims[1])).collect();
                if dims.iter().any(|d| d == "576x576") { for v in gv.iter().take(6) { eprintln!("[SCV] x={:.1} y={:.1} tc0={:?} tc1={:?} w={}", (v.pos[0]/v.pos[3]+1.0)*320.0, (1.0-v.pos[1]/v.pos[3])*264.0, v.tc[0], v.tc[1], v.pos[3]); } eprintln!("[SCS] su={:?} proj={:?} sc={:#x},{:#x} off={:#x}", &uni_dbg(su)[32..40], (0..7).map(|i| f32::from_bits(self.xf[0x1020 + i])).collect::<Vec<_>>(), self.bp[0x20], self.bp[0x21], self.bp[0x59]); }
                eprintln!("[SCB] blend={:#x} zmode={:#x} acomp={:#x} stages={:?}", blend, zmode, su.acomp, su.stages.iter().map(|s| (s.c, s.a, s.map, s.coord, s.tex_en, s.ras_chan)).collect::<Vec<_>>());
                eprintln!("[SC] sc={:?} bbox=({:.0},{:.0})-({:.0},{:.0}) tex={:?} box=({:?}) vp={:?}", sc, x0, y0, x1, y1, dims, self.scissor_origin(), (0..6).map(|i| f32::from_bits(self.xf[0x101A + i])).collect::<Vec<_>>());
            }
        }
        if let Some(v) = { static DL: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new(); DL.get_or_init(|| std::env::var("GC_DRAWLOG").ok()).clone() } { if let Some(fr) = { let g = crate::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed); if v == "auto" { use std::sync::atomic::{AtomicU64, AtomicU32, Ordering::Relaxed}; static PF: AtomicU64 = AtomicU64::new(0); static NPF: AtomicU32 = AtomicU32::new(0); if STEP_ON.load(Relaxed) { if PF.load(Relaxed) != g { PF.store(g, Relaxed); NPF.fetch_add(1, Relaxed); } if NPF.load(Relaxed) == 6 { Some(g) } else { None } } else { None } } else if let Some((a, b)) = v.split_once('-') { if g >= a.parse().unwrap_or(1) && g <= b.parse().unwrap_or(0) { Some(g) } else { None } } else { v.parse::<u64>().ok() } } { if crate::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed) == fr {
            let (mut x0, mut y0, mut x1, mut y1) = (1e9f32, 1e9f32, -1e9f32, -1e9f32);
            for v in gv { let w = v.pos[3]; let (x, y) = ((v.pos[0] / w + 1.0) * 320.0, (1.0 - v.pos[1] / w) * 264.0); x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y); }
            let dims: Vec<String> = su.maps.iter().enumerate().filter(|(i, _)| su.stages.iter().any(|s| s.tex_en && s.map == *i)).map(|(_, m)| format!("{}x{}{}@{:X}f{}", m.dims[0], m.dims[1], if m.gpu_id != 0 { "(efb)" } else { "" }, m.addr, m.fmt)).collect();
            { let pmi = (self.cp[0x30] & 0x3F) as usize; let m: Vec<f32> = (0..12).map(|i| f32w(*self.xf.get(pmi * 4 + i).unwrap_or(&0))).collect();
              let det = m[0]*(m[5]*m[10]-m[6]*m[9]) - m[1]*(m[4]*m[10]-m[6]*m[8]) + m[2]*(m[4]*m[9]-m[5]*m[8]);
              eprintln!("[DRAWM] pmi={} det={:.3} t=({:.1},{:.1},{:.1}) ry=({:.2},{:.2},{:.2})", pmi, det, m[3], m[7], m[11], m[4], m[5], m[6]); }
            eprintln!("[DRAW] f={} tris={} bbox=({:.0},{:.0})-({:.0},{:.0}) tex={:?} stages={} blend={:#x} zmode={:#x} cull={} acomp={:#x} fog={} z=[{:.3}..{:.3}]", crate::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed), gv.len() / 3, x0, y0, x1, y1, dims, su.stages.len(), blend, zmode, (self.bp[0] >> 14) & 3, su.acomp, su.fog_on,
                gv.iter().map(|v| v.pos[2] / v.pos[3]).fold(1e9f32, f32::min), gv.iter().map(|v| v.pos[2] / v.pos[3]).fold(-1e9f32, f32::max));
        } } }
        if crate::gx_flag("GC_GNDLOG") && gv.len() / 3 == 40 && su.maps.iter().any(|m| m.addr == 0x1085700) {
            use std::sync::atomic::{AtomicU32, Ordering::Relaxed}; static GN: AtomicU32 = AtomicU32::new(0);
            if GN.fetch_add(1, Relaxed) < 6 {
                let pmi = (self.cp[0x30] & 0x3F) as usize;
                let m: Vec<f32> = (0..12).map(|i| f32w(*self.xf.get(pmi * 4 + i).unwrap_or(&0))).collect();
                let proj: Vec<f32> = (0..7).map(|i| f32w(*self.xf.get(0x1020 + i).unwrap_or(&0))).collect();
                let vp: Vec<f32> = (0..6).map(|i| f32w(*self.xf.get(0x101A + i).unwrap_or(&0))).collect();
                eprintln!("[GND] pmi={} m={:?}\n[GND] proj={:?} vp={:?}", pmi, m, proj, vp);
                for v in gv.iter().take(12) { eprintln!("[GND]  pos={:?} tc0={:?}", v.pos, v.tc[0]); }
            }
        }
        if crate::gx_flag("GC_NOGPU") { return; }
        let key = su.gpu_key(); let uni = su.gpu_uniforms();
        let su2 = su.clone();
        self.gpu.as_mut().unwrap().add_draw(key, &mut || su2.gen_wgsl(), blend, zmode, &uni, tex, samp, sc, gv);
    }

    fn fill(&mut self, v0: Vtx, v1: Vtx, v2: Vtx, zmode: u32, cull: u32, blend: u32, su: &Arc<TevSetup>) {
        if v0.w <= 0.0 && v1.w <= 0.0 && v2.w <= 0.0 && self.xf.get(0x1026).copied().unwrap_or(0) == 0 { return; }
        let area = (v1.x - v0.x) * (v2.y - v0.y) - (v2.x - v0.x) * (v1.y - v0.y);
        if area == 0.0 { return; }
        // GX: Vorderseite = gegen den Uhrzeigersinn (im Bildschirmraum mit y nach unten: area < 0)
        let front = area < 0.0;
        match cull { 1 if front => return, 2 if !front => return, 3 => return, _ => {} }
        // Scissor-Rechteck (bp 0x20 = links/oben, 0x21 = rechts/unten, jeweils +342)
        let (s0, s1) = (self.bp[0x20], self.bp[0x21]);
        let (bx, by) = self.scissor_origin();
        let (sx0, sy0) = (((s0 >> 12) & 0x7FF) as f32 - bx, (s0 & 0x7FF) as f32 - by);
        let (sx1, sy1) = (((s1 >> 12) & 0x7FF) as f32 - bx, (s1 & 0x7FF) as f32 - by);
        let (lx, hx, ly, hy) = if sx1 >= sx0 && sy1 >= sy0 && sx1 < 4096.0 { (sx0.max(0.0), sx1.min(EFB_W as f32 - 1.0), sy0.max(0.0), sy1.min(EFB_H as f32 - 1.0)) } else { (0.0, EFB_W as f32 - 1.0, 0.0, EFB_H as f32 - 1.0) };
        let minx = v0.x.min(v1.x).min(v2.x).floor().max(lx) as i32;
        let maxx = v0.x.max(v1.x).max(v2.x).ceil().min(hx) as i32;
        let miny = v0.y.min(v1.y).min(v2.y).floor().max(ly) as i32;
        let maxy = v0.y.max(v1.y).max(v2.y).ceil().min(hy) as i32;
        if maxx < minx || maxy < miny { return; }
        STAT_TRI.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.pending.push(TriJob { v: [v0, v1, v2], zmode, blend, su: su.clone(), area, minx, maxx, miny, maxy });
        if self.pending.len() >= 30000 { self.flush_raster(); }
    }

    /// Verarbeitet die gesammelten Dreiecke bandweise parallel (Reihenfolge pro Pixel bleibt erhalten).
    pub(super) fn flush_raster(&mut self) {
        if self.pending.is_empty() { return; }
        let jobs = std::mem::take(&mut self.pending);
        const BAND: usize = 8;
        let nb = (EFB_H + BAND - 1) / BAND;
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); nb];
        for (n, j) in jobs.iter().enumerate() {
            for b in (j.miny.max(0) as usize / BAND)..=((j.maxy.max(0) as usize / BAND).min(nb - 1)) { lists[b].push(n as u32); }
        }
        let cptr = SP(self.efb.color.as_mut_ptr()); let dptr = SP(self.efb.depth.as_mut_ptr());
        use rayon::prelude::*;
        lists.par_iter().enumerate().for_each(|(b, l)| {
            let (y0, y1) = ((b * BAND) as i32, ((b + 1) * BAND - 1) as i32);
            for &n in l { raster_job(&jobs[n as usize], y0, y1, &cptr, &dptr); }
        });
    }
}

struct SP<T>(*mut T); unsafe impl<T> Send for SP<T> {} unsafe impl<T> Sync for SP<T> {}
impl<T> SP<T> { fn get(&self) -> *mut T { self.0 } }

pub(super) struct TriJob { v: [Vtx; 3], zmode: u32, blend: u32, su: Arc<TevSetup>, area: f32, minx: i32, maxx: i32, miny: i32, maxy: i32 }

fn raster_job(j: &TriJob, ylo: i32, yhi: i32, cptr: &SP<[f32; 4]>, dptr: &SP<f32>) {
    let (v0, v1, v2) = (j.v[0], j.v[1], j.v[2]);
    let (zmode, blend, area, minx, maxx) = (j.zmode, j.blend, j.area, j.minx, j.maxx);
    let su: &TevSetup = &j.su;
        let zen = zmode & 1 != 0; let zfunc = (zmode >> 1) & 7; let zupd = (zmode >> 4) & 1 != 0;
        let blend_en = blend & 1 != 0;
        let (sf, df) = ((blend >> 8) & 7, (blend >> 5) & 7);
        let inv_area = 1.0 / area;
        let (iw0, iw1, iw2) = (1.0 / v0.w.max(1e-8), 1.0 / v1.w.max(1e-8), 1.0 / v2.w.max(1e-8));
        let ntc = su.max_coord() + 1;
        let row = |y: i32| {
            // Spannweite der Zeile analytisch bestimmen (Kantenfunktionen sind linear in x)
            let py = y as f32 + 0.5;
            let (a0, b0) = (v1.y - v2.y, v1.x * (v2.y - py) - v2.x * (v1.y - py));
            let (a1, b1) = (v2.y - v0.y, v2.x * (v0.y - py) - v0.x * (v2.y - py));
            let (a2, b2) = (-(a0 + a1), area - b0 - b1);
            let (mut lo, mut hi) = (minx as f32 - 1.0, maxx as f32 + 1.0);
            for &(a, b) in &[(a0, b0), (a1, b1), (a2, b2)] {
                let k = a / area;
                if k.abs() < 1e-12 { if b / area < 0.0 { return; } continue; }
                let edge = -(b / area) / k - 0.5;     // x-Wert, an dem die Gewichtsfunktion null wird
                if k > 0.0 { if edge > lo { lo = edge; } } else if edge < hi { hi = edge; }
            }
            let (x0, x1) = (((lo - 1.0).floor() as i32).max(minx), ((hi + 1.0).ceil() as i32).min(maxx));
            if x1 >= x0 { STAT_COV.fetch_add((x1 - x0 + 1) as u64, std::sync::atomic::Ordering::Relaxed); }
            let mut nev = 0u64;
            for x in x0..=x1 {
                let px = x as f32 + 0.5;
                let w0 = (a0 * px + b0) * inv_area;
                let w1 = (a1 * px + b1) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                let z = w0 * v0.z + w1 * v1.z + w2 * v2.z;
                let i = y as usize * EFB_W + x as usize;
                if zen {
                    let d = unsafe { *dptr.get().add(i) };
                    let pass = match zfunc { 0 => false, 1 => z < d, 2 => z == d, 3 => z <= d, 4 => z > d, 5 => z != d, 6 => z >= d, _ => true };
                    if !pass { continue; }
                }
                // perspektivisch korrekte Gewichte
                let (p0, p1, p2) = (w0 * iw0, w1 * iw1, w2 * iw2);
                let ps = p0 + p1 + p2;
                let (q0, q1, q2) = if ps.abs() > 1e-20 { (p0 / ps, p1 / ps, p2 / ps) } else { (w0, w1, w2) };
                let mut ras = [0f32; 4];
                for k in 0..4 { ras[k] = q0 * v0.c[k] + q1 * v1.c[k] + q2 * v2.c[k]; }
                let mut tcs = [[0f32; 2]; 8];
                for t in 0..ntc { for k in 0..2 { tcs[t][k] = q0 * v0.tc[t][k] + q1 * v1.tc[t][k] + q2 * v2.tc[t][k]; } }
                nev += 1;
                let mut c = match su.eval(&ras, &tcs) { Some(c) => c, None => continue };
                if su.fog_on {
                    let z24 = q0 * v0.z24 + q1 * v1.z24 + q2 * v2.z24;
                    let f = su.fog_factor(z24);
                    for k in 0..3 { c[k] = c[k] * (1.0 - f) + su.fog_color[k] * f; }
                }
                if zupd { unsafe { *dptr.get().add(i) = z; } }
                let d = unsafe { *cptr.get().add(i) };
                let (cm, am) = ((blend >> 3) & 1 != 0, (blend >> 4) & 1 != 0);
                let mut o = [c[0], c[1], c[2], c[3]];
                if blend_en {
                    let fac = |f: u32, src: [f32; 4], dst: [f32; 4], k: usize| -> f32 {
                        match f { 0 => 0.0, 1 => 1.0, 2 => src[k], 3 => 1.0 - src[k], 4 => src[3], 5 => 1.0 - src[3], 6 => dst[3], _ => 1.0 - dst[3] }
                    };
                    for k in 0..3 {
                        let (sv, dv) = (c[k] * fac(sf, c, d, k), d[k] * fac(df, d, c, k));
                        o[k] = if blend & 0x800 != 0 { (dv - sv).clamp(0.0, 1.0) } else { (sv + dv).min(1.0) };
                    }
                } else if blend & 2 != 0 {
                    let q = |f: f32| (f.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                    for k in 0..4 {
                        let (sv, dv) = (q(c[k]), q(d[k]));
                        let r = match (blend >> 12) & 15 { 0 => 0, 1 => sv & dv, 2 => sv & !dv, 3 => sv, 4 => !sv & dv, 5 => dv, 6 => sv ^ dv, 7 => sv | dv, 8 => !(sv | dv), 9 => !(sv ^ dv), 10 => !dv, 11 => sv | !dv, 12 => !sv, 13 => !sv | dv, 14 => !(sv & dv), _ => 255 } & 255;
                        o[k] = r as f32 / 255.0;
                    }
                }
                unsafe { *cptr.get().add(i) = [if cm { o[0] } else { d[0] }, if cm { o[1] } else { d[1] }, if cm { o[2] } else { d[2] }, if am { o[3] } else { d[3] }] }; 
            }
            STAT_EVAL.fetch_add(nev, std::sync::atomic::Ordering::Relaxed);
        };
    for y in j.miny.max(ylo)..=j.maxy.min(yhi) { row(y); }
}

// ============================== Texturen & TEV ==============================

pub struct Tex { pub w: usize, pub h: usize, pub px: Vec<[u8; 4]> }

#[derive(Clone)]
struct Map { tex: Option<Arc<Tex>>, wrap_s: u32, wrap_t: u32, linear: bool, dims: [f32; 2], gpu_id: u32, addr: u32, fmt: u32 }

#[derive(Clone, Copy, Default)]
struct Stage { c: u32, a: u32, map: usize, coord: usize, tex_en: bool, ras_chan: u32, ksel_c: u32, ksel_a: u32 }

pub struct TevSetup {
    stages: Vec<Stage>,
    maps: Vec<Map>,
    regs: [[f32; 4]; 4],   // PREV, R0, R1, R2
    konst: [[f32; 4]; 4],
    acomp: u32,
    su: [[f32; 2]; 8],     // Texturkoordinaten-Skalierung (SU_SSIZE/TSIZE + 1)
    fog: [u32; 5],         // bp 0xEE..0xF2
    swaps: [[usize; 4]; 4],// Swap-Tabellen (R,G,B,A -> Quellkanal)
    fog_on: bool,
    fog_color: [f32; 3],
    gcache: std::sync::OnceLock<(u64, [f32; 72])>,   // gpu_key + gpu_uniforms, einmal pro Setup berechnet
}

fn konst_frac(sel: u32) -> f32 { match sel { 0 => 1.0, 1 => 0.875, 2 => 0.75, 3 => 0.625, 4 => 0.5, 5 => 0.375, 6 => 0.25, _ => 0.125 } }

fn sext11(v: u32) -> f32 { let x = (v & 0x7FF) as i32; (if x & 0x400 != 0 { x - 0x800 } else { x }) as f32 / 255.0 }

fn cmp(f: u32, a: u32, r: u32) -> bool { match f { 0 => false, 1 => a < r, 2 => a == r, 3 => a <= r, 4 => a > r, 5 => a != r, 6 => a >= r, _ => true } }

pub static STAT_TRI: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static STAT_COV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static STAT_EVAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static STAT_PIX: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DBGV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DBGN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
mod tevgpu;

impl TevSetup {
    /// Fog-Faktor 0..1 aus 24-Bit-Tiefe (Formeln nach GX-Dokumentation/Dolphin)
    fn fog_factor(&self, z24: f32) -> f32 {
        let fl = |v: u32| f32::from_bits(((v >> 19) & 1) << 31 | ((v >> 11) & 0xFF) << 23 | (v & 0x7FF) << 12);
        let a = fl(self.fog[0]); let c = fl(self.fog[3]);
        let bmag = (self.fog[1] & 0xFF_FFFF) as f32; let bshift = self.fog[2] & 31;
        let proj = (self.fog[3] >> 20) & 1 != 0; let fsel = (self.fog[3] >> 21) & 7;
        let ze = if !proj { let den = bmag - ((z24 as u32) >> bshift) as f32; if den.abs() < 1e-6 { 0.0 } else { a / den } } else { a * (z24 / 16777215.0) };
        let mut f = (ze - c).clamp(0.0, 1.0);
        match fsel {
            4 => f = 1.0 - (-8.0 * f).exp2(),
            5 => f = 1.0 - (-8.0 * f * f).exp2(),
            6 => { f = 1.0 - f; f = 1.0 - (-8.0 * f).exp2(); }
            7 => { f = 1.0 - f; f = 1.0 - (-8.0 * f * f).exp2(); }
            _ => {}
        }
        f.clamp(0.0, 1.0)
    }
    fn max_coord(&self) -> usize { self.stages.iter().map(|s| s.coord).max().unwrap_or(0).min(7) }
    fn has_cmp(&self) -> bool { self.stages.iter().any(|s| (s.c >> 16) & 3 == 3 || (s.a >> 16) & 3 == 3) }
    fn uses_chan1(&self) -> bool { self.stages.iter().any(|s| s.ras_chan == 1) }
    pub fn eval(&self, ras: &[f32; 4], tcs: &[[f32; 2]; 8]) -> Option<[f32; 4]> {
        let mut r = self.regs; // [prev, r0, r1, r2] je RGBA
        for st in &self.stages {
            // Texturfarbe
            let mut texc = [0f32; 3]; let mut texa = 0f32;
            if st.tex_en {
                if let Some(m) = self.maps.get(st.map) {
                    if let Some(t) = &m.tex {
                        let tc = tcs[st.coord.min(7)];
                        let sc = self.su[st.coord.min(7)];
                        let px = sample(t, tc[0] * sc[0] / t.w as f32, tc[1] * sc[1] / t.h as f32, m.wrap_s, m.wrap_t, m.linear);
                        let sw = &self.swaps[((st.a >> 2) & 3) as usize];
                        texc = [px[sw[0]], px[sw[1]], px[sw[2]]]; texa = px[sw[3]];
                    }
                }
            }
            let dbg = DBGV.load(std::sync::atomic::Ordering::Relaxed) && DBGN.load(std::sync::atomic::Ordering::Relaxed) < 14;
            if dbg && st.tex_en { eprintln!("[EV] map{} coord{} tc={:?} texc={:?} a={}", st.map, st.coord, tcs[st.coord.min(7)], texc, texa); }
            let rsw = &self.swaps[(st.a & 3) as usize];
            let ras_c = [ras[rsw[0]], ras[rsw[1]], ras[rsw[2]]]; let ras_a = ras[rsw[3]];
            let kc = konst_color(self, st.ksel_c); let ka = konst_alpha(self, st.ksel_a);
            let inp_c = |i: u32| -> [f32; 3] {
                match i {
                    0 => [r[0][0], r[0][1], r[0][2]], 1 => [r[0][3]; 3],
                    2 => [r[1][0], r[1][1], r[1][2]], 3 => [r[1][3]; 3],
                    4 => [r[2][0], r[2][1], r[2][2]], 5 => [r[2][3]; 3],
                    6 => [r[3][0], r[3][1], r[3][2]], 7 => [r[3][3]; 3],
                    8 => texc, 9 => [texa; 3], 10 => ras_c, 11 => [ras_a; 3],
                    12 => [1.0; 3], 13 => [0.5; 3], 14 => kc, _ => [0.0; 3],
                }
            };
            let inp_a = |i: u32| -> f32 {
                match i { 0 => r[0][3], 1 => r[1][3], 2 => r[2][3], 3 => r[3][3], 4 => texa, 5 => ras_a, 6 => ka, _ => 0.0 }
            };
            let c = st.c; let al = st.a;
            let (d, cc, b, a) = (c & 15, (c >> 4) & 15, (c >> 8) & 15, (c >> 12) & 15);
            let bias = match (c >> 16) & 3 { 1 => 0.5, 2 => -0.5, _ => 0.0 };
            let sub = (c >> 18) & 1 != 0; let clamp = (c >> 19) & 1 != 0;
            let scale = match (c >> 20) & 3 { 1 => 2.0, 2 => 4.0, 3 => 0.5, _ => 1.0 };
            let dest = ((c >> 22) & 3) as usize;
            let (ia, ib, ic, id) = (inp_c(a), inp_c(b), inp_c(cc), inp_c(d));
            let mut out = [0f32; 4];
            if (c >> 16) & 3 == 3 {
                // Vergleichsmodus: d + (a ? b : 0) mit a>b bzw. a==b auf 8-Bit-Werten
                let q8 = |f: f32| (f.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                let (xa, xb) = ([q8(ia[0]), q8(ia[1]), q8(ia[2])], [q8(ib[0]), q8(ib[1]), q8(ib[2])]);
                let sel = (c >> 20) & 3; let eq = (c >> 18) & 1 != 0;
                let t = |x: u32, y: u32| if eq { x == y } else { x > y };
                let conds: [bool; 3] = match sel {
                    0 => { let r = t(xa[0], xb[0]); [r, r, r] }
                    1 => { let r = t((xa[1] << 8) | xa[0], (xb[1] << 8) | xb[0]); [r, r, r] }
                    2 => { let r = t((xa[2] << 16) | (xa[1] << 8) | xa[0], (xb[2] << 16) | (xb[1] << 8) | xb[0]); [r, r, r] }
                    _ => [t(xa[0], xb[0]), t(xa[1], xb[1]), t(xa[2], xb[2])],
                };
                for k in 0..3 { let mut v = id[k] + if conds[k] { ic[k] } else { 0.0 }; if clamp { v = v.clamp(0.0, 1.0); } out[k] = v; }
            } else {
            for k in 0..3 {
                let mix = (1.0 - ic[k]) * ia[k] + ic[k] * ib[k];
                let mut v = (id[k] + if sub { -mix } else { mix } + bias) * scale;
                if clamp { v = v.clamp(0.0, 1.0); }
                out[k] = v;
            }
            }
            let (ad, ac, ab, aa) = ((al >> 4) & 7, (al >> 7) & 7, (al >> 10) & 7, (al >> 13) & 7);
            let abias = match (al >> 16) & 3 { 1 => 0.5, 2 => -0.5, _ => 0.0 };
            let asub = (al >> 18) & 1 != 0; let aclamp = (al >> 19) & 1 != 0;
            let ascale = match (al >> 20) & 3 { 1 => 2.0, 2 => 4.0, 3 => 0.5, _ => 1.0 };
            let adest = ((al >> 22) & 3) as usize;
            let amix = (1.0 - inp_a(ac)) * inp_a(aa) + inp_a(ac) * inp_a(ab);
            let mut av = if (al >> 16) & 3 == 3 {
                let q8 = |f: f32| (f.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                let (x, y) = (q8(inp_a(aa)), q8(inp_a(ab)));
                inp_a(ad) + if (if asub { x == y } else { x > y }) { inp_a(ac) } else { 0.0 }
            } else { (inp_a(ad) + if asub { -amix } else { amix } + abias) * ascale };
            if aclamp { av = av.clamp(0.0, 1.0); }
            // Ziel schreiben (Farbe und Alpha können in verschiedene Register gehen)
            if dbg { eprintln!("[EV]   out={:?} av={}", out, av); }
            r[dest][0] = out[0]; r[dest][1] = out[1]; r[dest][2] = out[2];
            r[adest][3] = av;
        }
        if DBGV.load(std::sync::atomic::Ordering::Relaxed) { DBGN.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        let o = [r[0][0].clamp(0.0, 1.0), r[0][1].clamp(0.0, 1.0), r[0][2].clamp(0.0, 1.0), r[0][3].clamp(0.0, 1.0)];
        // Alpha-Test
        let ar = self.acomp;
        let (ref0, ref1) = (ar & 0xFF, (ar >> 8) & 0xFF);
        let (c0, c1, lg) = ((ar >> 16) & 7, (ar >> 19) & 7, (ar >> 22) & 3);
        let av = (o[3] * 255.0 + 0.5) as u32;
        let (t0, t1) = (cmp(c0, av, ref0), cmp(c1, av, ref1));
        let pass = match lg { 0 => t0 && t1, 1 => t0 || t1, 2 => t0 != t1, _ => t0 == t1 };
        if !pass { return None; }
        Some(o)
    }
}

fn konst_color(su: &TevSetup, sel: u32) -> [f32; 3] {
    match sel {
        0..=7 => [konst_frac(sel); 3],
        12..=15 => { let k = su.konst[(sel - 12) as usize]; [k[0], k[1], k[2]] }
        16..=19 => [su.konst[(sel - 16) as usize][0]; 3],
        20..=23 => [su.konst[(sel - 20) as usize][1]; 3],
        24..=27 => [su.konst[(sel - 24) as usize][2]; 3],
        28..=31 => [su.konst[(sel - 28) as usize][3]; 3],
        _ => [1.0; 3],
    }
}
fn konst_alpha(su: &TevSetup, sel: u32) -> f32 {
    match sel {
        0..=7 => konst_frac(sel),
        16..=19 => su.konst[(sel - 16) as usize][0],
        20..=23 => su.konst[(sel - 20) as usize][1],
        24..=27 => su.konst[(sel - 24) as usize][2],
        28..=31 => su.konst[(sel - 28) as usize][3],
        _ => 1.0,
    }
}

#[inline(always)]
fn wrap(v: i64, n: i64, mode: u32) -> usize {
    if v >= 0 && v < n { return v as usize; }
    match mode {
        1 => v.rem_euclid(n) as usize,
        2 => { let m = v.rem_euclid(2 * n); (if m >= n { 2 * n - 1 - m } else { m }) as usize }
        _ => v.clamp(0, n - 1) as usize,
    }
}

#[inline(always)]
fn tof(p: [u8; 4]) -> [f32; 4] { const K: f32 = 1.0 / 255.0; [p[0] as f32 * K, p[1] as f32 * K, p[2] as f32 * K, p[3] as f32 * K] }

fn sample(t: &Tex, s: f32, tt: f32, ws: u32, wt: u32, linear: bool) -> [f32; 4] {
    if !linear {
        let x = (s * t.w as f32).floor() as i64;
        let y = (tt * t.h as f32).floor() as i64;
        return tof(t.px[wrap(y, t.h as i64, wt) * t.w + wrap(x, t.w as i64, ws)]);
    }
    let fx = s * t.w as f32 - 0.5; let fy = tt * t.h as f32 - 0.5;
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (ax, ay) = (fx - x0 as f32, fy - y0 as f32);
    let g = |x: i64, y: i64| tof(t.px[wrap(y, t.h as i64, wt) * t.w + wrap(x, t.w as i64, ws)]);
    let (p00, p10, p01, p11) = (g(x0, y0), g(x0 + 1, y0), g(x0, y0 + 1), g(x0 + 1, y0 + 1));
    let mut o = [0f32; 4];
    for k in 0..4 { o[k] = (p00[k] * (1.0 - ax) + p10[k] * ax) * (1.0 - ay) + (p01[k] * (1.0 - ax) + p11[k] * ax) * ay; }
    o
}

fn rgb565(v: u16) -> [f32; 4] { [((v >> 11) & 31) as f32 / 31.0, ((v >> 5) & 63) as f32 / 63.0, (v & 31) as f32 / 31.0, 1.0] }
fn rgb5a3(v: u16) -> [f32; 4] {
    if v & 0x8000 != 0 { [((v >> 10) & 31) as f32 / 31.0, ((v >> 5) & 31) as f32 / 31.0, (v & 31) as f32 / 31.0, 1.0] }
    else { [((v >> 8) & 15) as f32 / 15.0, ((v >> 4) & 15) as f32 / 15.0, (v & 15) as f32 / 15.0, ((v >> 12) & 7) as f32 / 7.0] }
}

fn decode_tex(d: &[u8], w: usize, h: usize, fmt: u32, pal: Option<(&[u8], u32)>) -> Tex {
    let mut px = vec![[1.0, 0.0, 1.0, 1.0]; w * h];
    let be16 = |o: usize| -> u16 { ((*d.get(o).unwrap_or(&0) as u16) << 8) | *d.get(o + 1).unwrap_or(&0) as u16 };
    let by = |o: usize| -> u8 { *d.get(o).unwrap_or(&0) };
    let mut put = |x: usize, y: usize, c: [f32; 4]| { if x < w && y < h { px[y * w + x] = c; } };
    match fmt {
        0 => { // I4 8x8
            let mut o = 0; for ty in (0..h).step_by(8) { for tx in (0..w).step_by(8) {
                for y in 0..8 { for x in 0..8 { let b = by(o + y * 4 + x / 2); let v = if x & 1 == 0 { b >> 4 } else { b & 15 } as f32 / 15.0; put(tx + x, ty + y, [v, v, v, v]); } }
                o += 32; } }
        }
        1 => { // I8 8x4
            let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(8) {
                for y in 0..4 { for x in 0..8 { let v = by(o + y * 8 + x) as f32 / 255.0; put(tx + x, ty + y, [v, v, v, v]); } }
                o += 32; } }
        }
        2 => { // IA4 8x4
            let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(8) {
                for y in 0..4 { for x in 0..8 { let b = by(o + y * 8 + x); let a = (b >> 4) as f32 / 15.0; let i = (b & 15) as f32 / 15.0; put(tx + x, ty + y, [i, i, i, a]); } }
                o += 32; } }
        }
        3 => { // IA8 4x4
            let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(4) {
                for y in 0..4 { for x in 0..4 { let a = by(o + (y * 4 + x) * 2) as f32 / 255.0; let i = by(o + (y * 4 + x) * 2 + 1) as f32 / 255.0; put(tx + x, ty + y, [i, i, i, a]); } }
                o += 32; } }
        }
        4 | 5 => {
            let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(4) {
                for y in 0..4 { for x in 0..4 { let v = be16(o + (y * 4 + x) * 2); put(tx + x, ty + y, if fmt == 4 { rgb565(v) } else { rgb5a3(v) }); } }
                o += 32; } }
        }
        6 => { // RGBA8: 4x4, 32 Byte AR, 32 Byte GB
            let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(4) {
                for y in 0..4 { for x in 0..4 {
                    let i = y * 4 + x;
                    let (a, r) = (by(o + i * 2), by(o + i * 2 + 1));
                    let (g, b) = (by(o + 32 + i * 2), by(o + 32 + i * 2 + 1));
                    put(tx + x, ty + y, [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0]);
                } }
                o += 64; } }
        }
        8 | 9 | 10 => { // C4 / C8 / C14X2 mit Palette
            let (pb, pf) = pal.unwrap_or((&[], 2));
            let look = |i: usize| -> [f32; 4] {
                let o = i * 2;
                if o + 1 >= pb.len() { return [1.0, 0.0, 1.0, 1.0]; }
                let v = ((pb[o] as u16) << 8) | pb[o + 1] as u16;
                match pf { 0 => { let a = (v >> 8) as f32 / 255.0; let l = (v & 255) as f32 / 255.0; [l, l, l, a] } 1 => rgb565(v), _ => rgb5a3(v) }
            };
            match fmt {
                8 => { let mut o = 0; for ty in (0..h).step_by(8) { for tx in (0..w).step_by(8) {
                    for y in 0..8 { for x in 0..8 { let b = by(o + y * 4 + x / 2); let i = if x & 1 == 0 { b >> 4 } else { b & 15 } as usize; put(tx + x, ty + y, look(i)); } }
                    o += 32; } } }
                9 => { let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(8) {
                    for y in 0..4 { for x in 0..8 { put(tx + x, ty + y, look(by(o + y * 8 + x) as usize)); } }
                    o += 32; } } }
                _ => { let mut o = 0; for ty in (0..h).step_by(4) { for tx in (0..w).step_by(4) {
                    for y in 0..4 { for x in 0..4 { put(tx + x, ty + y, look((be16(o + (y * 4 + x) * 2) & 0x3FFF) as usize)); } }
                    o += 32; } } }
            }
        }
        14 => { // CMPR (DXT1), 8x8-Kacheln aus vier 4x4-Blöcken
            let mut o = 0; for ty in (0..h).step_by(8) { for tx in (0..w).step_by(8) {
                for sb in 0..4 {
                    let (bx, by_) = ((sb & 1) * 4, (sb >> 1) * 4);
                    let c0 = be16(o); let c1 = be16(o + 2);
                    let p0 = rgb565(c0); let p1 = rgb565(c1);
                    let mut pal = [p0, p1, [0.0; 4], [0.0; 4]];
                    if c0 > c1 {
                        for k in 0..3 { pal[2][k] = (2.0 * p0[k] + p1[k]) / 3.0; pal[3][k] = (p0[k] + 2.0 * p1[k]) / 3.0; }
                        pal[2][3] = 1.0; pal[3][3] = 1.0;
                    } else {
                        for k in 0..3 { pal[2][k] = (p0[k] + p1[k]) / 2.0; }
                        pal[2][3] = 1.0; pal[3] = [0.0, 0.0, 0.0, 0.0];
                    }
                    for y in 0..4 { let row = by(o + 4 + y); for x in 0..4 { let idx = (row >> (6 - 2 * x)) & 3; put(tx + bx + x, ty + by_ + y, pal[idx as usize]); } }
                    o += 8;
                } } }
        }
        _ => { for p in px.iter_mut() { *p = [0.5, 0.5, 0.5, 1.0]; } }
    }
    let q = |f: f32| (f.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    Tex { w, h, px: px.iter().map(|p| [q(p[0]), q(p[1]), q(p[2]), q(p[3])]).collect() }
}

impl Gx {
    /// TevSetup nur neu bauen, wenn sich Register oder Textur-Inhalt geaendert haben.
    fn setup_cached(&mut self) -> Arc<TevSetup> {
        let h = if self.h_cache.0 == self.bp_gen { self.h_cache.1 } else {
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for i in 0..0x100 { h = (h ^ self.bp[i] as u64).wrapping_mul(0x0000_0100_0000_01b3); }
            for r in self.creg.iter().chain(self.kreg.iter()) { for c in r { h = (h ^ c.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01b3); } }
            self.h_cache = (self.bp_gen, h); h
        };
        if let Some((k, sigs, su)) = &self.setup_cache {
            if *k == h && sigs.iter().all(|&(a, n, sg)| self.ram_sig(a, n) == sg) { return su.clone(); }
        }
        if let Some(list) = self.setup_map.get(&h) {
            if let Some((sg, su)) = list.iter().find(|(sigs, _)| sigs.iter().all(|&(a, n, sg)| self.ram_sig(a, n) == sg)) {
                let r = (h, sg.clone(), su.clone());
                let su = r.2.clone();
                self.setup_cache = Some(r);
                return su;
            }
        }
        let su = Arc::new(self.tev_setup());
        let mut sigs = Vec::new();
        for m in 0..8usize {
            if !su.stages.iter().any(|s| s.tex_en && s.map == m) { continue; }
            let (img0, img3) = if m < 4 { (0x88 + m, 0x94 + m) } else { (0xA8 + m - 4, 0xB4 + m - 4) };
            let i0 = self.bp[img0]; let addr = self.bp[img3] << 5;
            let (w, hh) = (((i0 & 0x3FF) + 1) as usize, (((i0 >> 10) & 0x3FF) + 1) as usize);
            let n = ((w + 7) & !7) * ((hh + 7) & !7) * 4;
            sigs.push((addr, n, self.ram_sig(addr, n)));
        }
        { let e = self.setup_map.entry(h).or_default(); if e.len() > 16 { e.clear(); } e.push((sigs.clone(), su.clone())); }
        self.setup_cache = Some((h, sigs, su.clone()));
        su
    }

    pub(super) fn tev_setup(&mut self) -> TevSetup { let t0 = std::time::Instant::now(); let r = self.tev_setup_inner(); super::prof_add(7, t0); r }
    fn tev_setup_inner(&mut self) -> TevSetup {
        let ntev = (((self.bp[0x00] >> 10) & 15) + 1) as usize;
        let mut stages = Vec::with_capacity(ntev);
        for i in 0..ntev.min(16) {
            let order = self.bp[0x28 + i / 2];
            let sh = if i % 2 == 0 { 0 } else { 12 };
            let map = ((order >> sh) & 7) as usize; let coord = ((order >> (sh + 3)) & 7) as usize;
            let en = (order >> (sh + 6)) & 1 != 0; let chan = (order >> (sh + 7)) & 7;
            let ks = self.bp[0xF6 + i / 2];
            let (kc, ka) = if i % 2 == 0 { ((ks >> 4) & 31, (ks >> 9) & 31) } else { ((ks >> 14) & 31, (ks >> 19) & 31) };
            stages.push(Stage { c: self.bp[0xC0 + 2 * i], a: self.bp[0xC1 + 2 * i], map, coord, tex_en: en, ras_chan: chan, ksel_c: kc, ksel_a: ka });
        }
        if crate::gx_flag("GC_TEVLOG") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let vid = (0..8usize).any(|m| { let i0 = self.bp[if m < 4 { 0x88 + m } else { 0xA8 + m - 4 }]; ((i0 >> 20) & 15) == 1 && (i0 & 0x3FF) == 287 });
            let n = if vid { N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) } else { 0 };
            let sk: u32 = std::env::var("GC_EVSKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            DBGV.store(vid && n >= sk, std::sync::atomic::Ordering::Relaxed);
            if vid && n >= sk && n < sk + 2 {
                eprintln!("[TEV] ntev={} blend={:06X} zmode={:06X}", ntev, self.bp[0x41], self.bp[0x40]);
                for (i, st) in stages.iter().enumerate() { eprintln!("[TEV]  st{} c={:06X} a={:06X} map={} coord={} en={} chan={} kc={} ka={}", i, st.c, st.a, st.map, st.coord, st.tex_en, st.ras_chan, st.ksel_c, st.ksel_a); }
                eprintln!("[TEV]  creg={:?} kreg={:?}", self.creg, self.kreg);
            }
        }
        let mut maps = Vec::new();
        for m in 0..8usize {
            let (mode_r, img0, img3) = if m < 4 { (0x80 + m, 0x88 + m, 0x94 + m) } else { (0xA0 + m - 4, 0xA8 + m - 4, 0xB4 + m - 4) };
            let used = stages.iter().any(|s| s.tex_en && s.map == m);
            let mode = self.bp[mode_r]; let i0 = self.bp[img0]; let addr = self.bp[img3] << 5;
            let (w, h, fmt) = (((i0 & 0x3FF) + 1) as usize, (((i0 >> 10) & 0x3FF) + 1) as usize, (i0 >> 20) & 15);
            let mut gpu_id = 0u32;
            if used && addr != 0 && self.gpu.is_some() {
                let sig = self.ram_sig(addr, ((w + 7) & !7) * ((h + 7) & !7) * 4);
                if let Some(g) = self.gpu.as_mut() { if let Some(id) = g.find_copy(addr, w as u32, h as u32, fmt, sig) { gpu_id = id; } }
            }
            let tex = if used && addr != 0 && gpu_id == 0 {
                let tlk = self.bp[if m < 4 { 0x98 + m } else { 0xB8 + m - 4 }];
                let key = (addr, w as u32, h as u32, fmt | ((tlk & 0xFFFFF) << 8), self.ram_sig(addr, ((w + 7) & !7) * ((h + 7) & !7) * 4));
                if let Some(t) = self.tex_cache.get(&key) { Some(t.clone()) } else {
                    let size = (((w + 7) & !7) * ((h + 7) & !7) * 4 + 64).min(0x200000);
                    let tl = tlk;
                    let pal = self.tluts.get(&(tl & 0x3FF)).cloned();
                    // Persistenter Cache über den Inhalt (Texturen ändern sich selten, Videoframes schon)
                    let hash = self.ram_slice(addr, size).map(|d| hash_bytes(d)).unwrap_or(0)
                        ^ pal.as_ref().map(|p| hash_bytes(p)).unwrap_or(0).rotate_left(17)
                        ^ ((w as u64) << 40 | (h as u64) << 20 | fmt as u64 | ((tl as u64 >> 10 & 3) << 56));
                    // Aendert sich der Inhalt an derselben Adresse, ist es eine dynamische Textur (Textoverlay, Video): kuenftig exakt pruefen
                    { let bits = match fmt { 0 | 8 | 14 => 4, 1 | 2 | 9 => 8, 3 | 4 | 5 | 10 => 16, _ => 32 };
                      let real = (((w + 7) & !7) * ((h + 7) & !7) * bits / 8 + 32).min(0x200000);
                      let now = crate::GAME_FRAMES.load(std::sync::atomic::Ordering::Relaxed);
                      let e = self.tex_last.entry(addr).or_insert((hash, 0, 0));
                      if e.0 != hash { e.2 = e.1; e.1 = now; e.0 = hash; if e.1 - e.2.min(e.1) < 60 && e.2 != 0 { self.dyn_tex.insert(addr, (real, std::cell::Cell::new(0))); } }
                      else if now.saturating_sub(e.1) > 180 { self.dyn_tex.remove(&addr); } }
                    if let Some(t) = self.tex_by_hash.get(&hash) { let t = t.clone(); self.tex_cache.insert(key, t.clone()); Some(t) } else {
                    let data = self.ram_u8(addr, size);
                    if crate::gx_flag("GC_TEXLOG") { eprintln!("[TEX] map{} addr={:08X} {}x{} fmt={}", m, addr, w, h, fmt); }
                    let t = Arc::new(decode_tex(&data, w, h, fmt, pal.as_ref().map(|p| (&p[..], (tl >> 10) & 3))));
                    if let Some(d) = if crate::gx_flag("GC_TEXDUMP") { std::env::var("GC_TEXDUMP").ok() } else { None } {
                        static CNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                        if (w == 288 || w == 576 || (w == 512 && std::env::var("GC_TEXW").is_ok())) && d.split(',').any(|x| x == format!("{}", fmt)) && { let c = CNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed); let sk: u32 = std::env::var("GC_TEXSKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0); c >= sk && c < sk + 6 } {
                            let mut o = format!("P6\n{} {}\n255\n", t.w, t.h).into_bytes();
                            for p in &t.px { for k in 0..3 { o.push(p[k]); } }
                            let _ = std::fs::write(format!("/tmp/tex_{:08X}_{}x{}_f{}.ppm", addr, w, h, fmt), o);
                        }
                    }
                    if self.tex_by_hash.len() > 5000 { self.tex_by_hash.clear(); }
                    self.tex_by_hash.insert(hash, t.clone());
                    self.tex_cache.insert(key, t.clone()); Some(t)
                    }
                }
            } else { None };
            maps.push(Map { tex, wrap_s: mode & 3, wrap_t: (mode >> 2) & 3, linear: (mode >> 4) & 1 != 0 || ((mode >> 5) & 7) >= 4, dims: [w as f32, h as f32], gpu_id, addr, fmt });
        }
        let regs = self.creg; let konst = self.kreg;
        let mut su = [[1.0f32; 2]; 8];
        for i in 0..8 { su[i] = [((self.bp[0x30 + 2 * i] & 0xFFFF) + 1) as f32, ((self.bp[0x31 + 2 * i] & 0xFFFF) + 1) as f32]; }
        let mut swaps = [[0usize, 1, 2, 3]; 4];
        for t in 0..4 { let (x, y) = (self.bp[0xF6 + 2 * t], self.bp[0xF7 + 2 * t]); swaps[t] = [(x & 3) as usize, ((x >> 2) & 3) as usize, (y & 3) as usize, ((y >> 2) & 3) as usize]; }
        TevSetup { stages, maps, regs, konst, acomp: self.bp[0xF3], su, fog: [self.bp[0xEE], self.bp[0xEF], self.bp[0xF0], self.bp[0xF1], self.bp[0xF2]], swaps,
            fog_on: ((self.bp[0xF1] >> 21) & 7) != 0 && !crate::gx_flag("GC_NOFOG"),
            fog_color: [((self.bp[0xF2] >> 16) & 255) as f32 / 255.0, ((self.bp[0xF2] >> 8) & 255) as f32 / 255.0, (self.bp[0xF2] & 255) as f32 / 255.0], gcache: std::sync::OnceLock::new() }
    }
}

fn hash_bytes(b: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for c in b.chunks_exact(8) { h = (h ^ u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])).wrapping_mul(0x1000_0000_01b3).rotate_left(23); }
    h
}

fn uni_dbg(su: &TevSetup) -> [f32; 72] { su.gpu_uniforms() }
