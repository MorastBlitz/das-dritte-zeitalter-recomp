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

/// `used` = bemalter Bereich (x0, y0, x1, y1), nur er muss zur GPU
pub struct Canvas { pub px: Vec<u8>, pub w: usize, pub h: usize, pub used: [usize; 4] }
impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas { Canvas { px: vec![0; w * h * 4], w, h, used: [w, h, 0, 0] } }
    /// Leeren; liefert den Bereich, der bisher bemalt war
    pub fn clear(&mut self) -> [usize; 4] {
        let u = std::mem::replace(&mut self.used, [self.w, self.h, 0, 0]);
        for y in u[1]..u[3] { let r = y * self.w; if u[0] < u[2] { self.px[(r + u[0]) * 4..(r + u[2]) * 4].fill(0); } }
        u
    }
    fn blend(&mut self, x: i32, y: i32, col: u32, a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0.0 { return; }
        let (ux, uy) = (x as usize, y as usize); let r = &mut self.used;
        r[0] = r[0].min(ux); r[1] = r[1].min(uy); r[2] = r[2].max(ux + 1); r[3] = r[3].max(uy + 1);
        let i = (uy * self.w + ux) * 4; let a = a.min(1.0);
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
    /// Deckendes Bild auf w x h Pixel skaliert (Mittelwert beim Verkleinern, sonst bilinear)
    pub fn image(&mut self, x: f32, y: f32, w: f32, h: f32, im: &Image) {
        let (x0, y0, w, h) = (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
        let (kx, ky) = (im.w as f32 / w as f32, im.h as f32 / h as f32); let n = kx.max(ky).ceil().max(1.0) as i32;
        let at = |fx: f32, fy: f32| -> [f32; 3] {
            let (fx, fy) = ((fx - 0.5).clamp(0.0, im.w as f32 - 1.0), (fy - 0.5).clamp(0.0, im.h as f32 - 1.0));
            let (ix, iy) = (fx as usize, fy as usize); let (tx, ty) = (fx - ix as f32, fy - iy as f32); let (jx, jy) = ((ix + 1).min(im.w - 1), (iy + 1).min(im.h - 1));
            let p = |x: usize, y: usize, k: usize| im.px[(y * im.w + x) * 3 + k] as f32;
            std::array::from_fn(|k| (p(ix, iy, k) * (1.0 - tx) + p(jx, iy, k) * tx) * (1.0 - ty) + (p(ix, jy, k) * (1.0 - tx) + p(jx, jy, k) * tx) * ty)
        };
        for yy in 0..h { for xx in 0..w {
            let mut s = [0f32; 3];
            for b in 0..n { for a in 0..n {
                let c = at((xx as f32 + (a as f32 + 0.5) / n as f32) * kx, (yy as f32 + (b as f32 + 0.5) / n as f32) * ky);
                for k in 0..3 { s[k] += c[k]; }
            } }
            let q = |v: f32| (v / (n * n) as f32 + 0.5) as u32;
            self.blend(x0 + xx, y0 + yy, q(s[0]) << 16 | q(s[1]) << 8 | q(s[2]), 1.0);
        } }
    }
    /// Deckendes Bild mit Maßstab `k` ab (ox, oy), am Rand der Fläche abgeschnitten. Bikubisch (Catmull-Rom), erst waagerecht, dann senkrecht;
    /// schnell genug, um das Bild bei voller Fenstergröße flüssig zu verschieben.
    pub fn image_zoom(&mut self, ox: f32, oy: f32, k: f32, im: &Image) {
        use rayon::prelude::*;
        let span = |o: f32, n: usize, max: usize| ((o.round().max(0.0) as usize).min(max), ((o + n as f32 * k).round().max(0.0) as usize).min(max));
        let ((x0, x1), (y0, y1)) = (span(ox, im.w, self.w), span(oy, im.h, self.h)); if x0 >= x1 || y0 >= y1 { return; }
        // Je Zielpunkt vier Quellpunkte mit Gewichten
        let taps = |a: usize, b: usize, o: f32, n: usize| -> Vec<([usize; 4], [f32; 4])> { (a..b).map(|p| {
            let s = (p as f32 + 0.5 - o) / k - 0.5; let i = s.floor(); let t = s - i;
            (std::array::from_fn(|j| (i as i32 + j as i32 - 1).clamp(0, n as i32 - 1) as usize),
             [((2.0 - t) * t - 1.0) * t * 0.5, ((3.0 * t - 5.0) * t * t + 2.0) * 0.5, ((4.0 - 3.0 * t) * t + 1.0) * t * 0.5, (t - 1.0) * t * t * 0.5])
        }).collect() };
        let (tx, ty) = (taps(x0, x1, ox, im.w), taps(y0, y1, oy, im.h)); let n = (x1 - x0) * 3;
        let (r0, r1) = ty.iter().flat_map(|t| t.0).fold((usize::MAX, 0), |(a, b), r| (a.min(r), b.max(r)));
        let mut rows = vec![0f32; (r1 - r0 + 1) * n];
        rows.par_chunks_mut(n).enumerate().for_each(|(r, out)| {
            let src = &im.px[(r0 + r) * im.w * 3..][..im.w * 3];
            for (o, (i, g)) in out.chunks_exact_mut(3).zip(&tx) { for c in 0..3 { o[c] = (0..4).map(|j| src[i[j] * 3 + c] as f32 * g[j]).sum(); } }
        });
        self.px.par_chunks_mut(self.w * 4).skip(y0).zip(&ty).for_each(|(line, (i, g))| {
            let r: [&[f32]; 4] = std::array::from_fn(|j| &rows[(i[j] - r0) * n..][..n]);
            for (x, o) in line[x0 * 4..x1 * 4].chunks_exact_mut(4).enumerate() {
                for c in 0..3 { let q = x * 3 + c; o[c] = (r[0][q] * g[0] + r[1][q] * g[1] + r[2][q] * g[2] + r[3][q] * g[3] + 0.5) as u8; }
                o[3] = 255;
            }
        });
        let u = &mut self.used; *u = [u[0].min(x0), u[1].min(y0), u[2].max(x1), u[3].max(y1)];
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

/// Bild als RGB
pub struct Image { pub px: Vec<u8>, pub w: usize, pub h: usize }
impl Image {
    pub fn load_png(path: &std::path::Path) -> Option<Image> {
        let mut d = png::Decoder::new(std::fs::File::open(path).ok()?);
        d.set_transformations(png::Transformations::normalize_to_color8());
        let mut r = d.read_info().ok()?; let mut b = vec![0; r.output_buffer_size()];
        let i = r.next_frame(&mut b).ok()?; let (w, h) = (i.width as usize, i.height as usize);
        let n = i.color_type.samples();
        let px = b[..w * h * n].chunks_exact(n).flat_map(|p| if n < 3 { [p[0]; 3] } else { [p[0], p[1], p[2]] }).collect();
        Some(Image { px, w, h })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoomed_image_is_cut_at_the_window_and_exact_at_full_size() {
        let im = Image { px: (0..8 * 6 * 3).map(|i| (i * 7 % 251) as u8).collect(), w: 8, h: 6 };
        let mut c = Canvas::new(5, 4); c.image_zoom(-2.0, -1.0, 1.0, &im);     // Ausschnitt ab Bildpunkt (2, 1)
        for y in 0..4 { for x in 0..5 { let (i, j) = ((y * 5 + x) * 4, ((y + 1) * 8 + x + 2) * 3); assert_eq!((&c.px[i..i + 3], c.px[i + 3]), (&im.px[j..j + 3], 255), "{x},{y}"); } }
        let mut c = Canvas::new(40, 30); c.image_zoom(4.0, 3.0, 3.0, &im);     // kleiner als das Fenster: daneben bleibt es leer
        assert_eq!(c.used, [4, 3, 28, 21]); assert_eq!(c.px[3], 0); assert_eq!(c.px[(3 * 40 + 4) * 4 + 3], 255);
    }
    #[test]
    fn clear_erases_exactly_the_used_area() {
        let mut c = Canvas::new(20, 10);
        c.rect(3.0, 2.0, 4.0, 5.0, 0.0, 0xFFFFFF, 1.0); c.rect(-5.0, 8.0, 7.0, 9.0, 0.0, 0xFF, 0.5);
        assert_eq!(c.used, [0, 2, 7, 10]);
        assert_eq!(c.clear(), [0, 2, 7, 10]); assert!(c.px.iter().all(|&b| b == 0)); assert_eq!(c.used, [20, 10, 0, 0]);
    }
}
