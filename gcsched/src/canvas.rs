//! Zeichenfläche der Menüebene: Flächen und geglättete Schrift (Systemschrift) auf RGBA mit eingerechneter Deckkraft.

use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;

pub struct Fonts { reg: Font, bold: Font, cache: HashMap<(char, u32, bool), (Metrics, Vec<u8>)> }
impl Fonts {
    pub fn load() -> Fonts {
        let f = |list: &[(&str, u32)]| list.iter().find_map(|(p, i)| Font::from_bytes(std::fs::read(p).ok()?, FontSettings { collection_index: *i, ..Default::default() }).ok()).expect("Systemschrift nicht gefunden");
        Fonts {
            reg: f(&[("/System/Library/Fonts/HelveticaNeue.ttc", 0), ("/System/Library/Fonts/Helvetica.ttc", 0), ("/System/Library/Fonts/Supplemental/Arial.ttf", 0)]),
            bold: f(&[("/System/Library/Fonts/HelveticaNeue.ttc", 1), ("/System/Library/Fonts/Helvetica.ttc", 1), ("/System/Library/Fonts/Supplemental/Arial Bold.ttf", 0)]),
            cache: HashMap::new(),
        }
    }
    fn font(&self, bold: bool) -> &Font { if bold { &self.bold } else { &self.reg } }
    pub fn width(&self, t: &str, px: f32, bold: bool) -> f32 { t.chars().map(|c| self.font(bold).metrics(c, px).advance_width).sum() }
    /// Kürzt den Text mit „…“, bis er in `max` passt
    pub fn fit(&self, t: &str, px: f32, bold: bool, max: f32) -> String {
        if self.width(t, px, bold) <= max { return t.into(); }
        let mut s: Vec<char> = t.chars().collect();
        while !s.is_empty() { s.pop(); let r = s.iter().collect::<String>().trim_end().to_string() + "…"; if self.width(&r, px, bold) <= max { return r; } }
        String::new()
    }
}

pub struct Canvas { pub px: Vec<u8>, pub w: usize, pub h: usize }
impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas { Canvas { px: vec![0; w * h * 4], w, h } }
    fn blend(&mut self, x: i32, y: i32, col: u32, a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0.0 { return; }
        let i = (y as usize * self.w + x as usize) * 4; let a = a.min(1.0);
        for k in 0..3 { let s = ((col >> (16 - 8 * k)) & 255) as f32; self.px[i + k] = (s * a + self.px[i + k] as f32 * (1.0 - a) + 0.5) as u8; }
        self.px[i + 3] = (255.0 * a + self.px[i + 3] as f32 * (1.0 - a) + 0.5) as u8;
    }
    /// Rechteck mit runden Ecken
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: u32, alpha: f32) {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        for py in y.floor() as i32..(y + h).ceil() as i32 { for px in x.floor() as i32..(x + w).ceil() as i32 {
            let qx = ((px as f32 + 0.5 - cx).abs() - w / 2.0 + r).max(0.0); let qy = ((py as f32 + 0.5 - cy).abs() - h / 2.0 + r).max(0.0);
            self.blend(px, py, col, alpha * (r + 0.5 - (qx * qx + qy * qy).sqrt()).clamp(0.0, 1.0));
        } }
    }
    /// Text, senkrecht um `cy` zentriert
    pub fn text(&mut self, f: &mut Fonts, x: f32, cy: f32, t: &str, px: f32, bold: bool, col: u32) {
        let base = (cy + px * 0.355).round(); let mut pen = x;   // Versalhöhe rund 0,71 em
        for c in t.chars() {
            if !f.cache.contains_key(&(c, px.to_bits(), bold)) { let g = f.font(bold).rasterize(c, px); f.cache.insert((c, px.to_bits(), bold), g); }
            let (m, b) = &f.cache[&(c, px.to_bits(), bold)];
            let (gx, gy) = ((pen + m.xmin as f32).round() as i32, base as i32 - m.height as i32 - m.ymin);
            for yy in 0..m.height { for xx in 0..m.width { let a = b[yy * m.width + xx]; if a > 0 { self.blend(gx + xx as i32, gy + yy as i32, col, a as f32 / 255.0); } } }
            pen += m.advance_width;
        }
    }
}
