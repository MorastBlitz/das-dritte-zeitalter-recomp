// Gehäuse eines alten Röhrenfernsehers. Wird nur bei neuer Fenstergröße einmal in eine Textur gezeichnet.
// Alle Maße in Bildhöhen (h), Licht kommt von oben. Rechnet linear, Ausgabe sRGB.
fn hash(p: vec2<f32>) -> f32 { let q = fract(p * vec2<f32>(0.1031, 0.1130)); let r = q + dot(q, q.yx + 33.33); return fract((r.x + r.y) * r.x * 43.17); }
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = fract(p); let s = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), s.x), mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), s.x), s.y);
}
fn fbm(p: vec2<f32>) -> f32 { return noise(p) * 0.5 + noise(p * 2.1 + 7.0) * 0.27 + noise(p * 4.3 + 19.0) * 0.15 + noise(p * 8.7 + 31.0) * 0.08; }
fn rbox(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 { let q = abs(p) - half + r; return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r; }

fn wood(p: vec2<f32>) -> vec3<f32> {
    let bend = fbm(vec2<f32>(p.x * 1.3, p.y * 3.0)) * 0.55;
    let ring = 0.5 + 0.5 * sin((p.y * 9.0 + bend * 5.0) * 6.2832);
    let fine = fbm(vec2<f32>(p.x * 14.0, p.y * 420.0));
    let pore = smoothstep(0.62, 0.80, noise(vec2<f32>(p.x * 45.0, p.y * 900.0)));
    let c = mix(vec3<f32>(0.060, 0.024, 0.010), vec3<f32>(0.190, 0.082, 0.032), ring * 0.55 + fine * 0.45);
    return c * (1.0 - 0.35 * pore) * (0.8 + 0.4 * fbm(p * 2.0 + 3.0));
}

// Drehknopf mit Skala; liefert Farbe und Deckkraft
fn knob(p: vec2<f32>, r: f32, angle: f32, px: f32) -> vec4<f32> {
    let l = length(p); let a = atan2(p.y, p.x);
    if (l > r * 1.75) { return vec4<f32>(0.0); }
    var c = vec3<f32>(0.0); var o = 0.0;
    // Striche rundum
    let seg = 6.2832 / 16.0; let t = abs(fract(a / seg + 0.5) - 0.5) * seg * l;
    let tick = (1.0 - smoothstep(r * 0.022, r * 0.022 + px, t)) * smoothstep(r * 1.34 - px, r * 1.34, l) * (1.0 - smoothstep(r * 1.54, r * 1.54 + px, l));
    c = vec3<f32>(0.42, 0.40, 0.34); o = tick * 0.8;
    // Schlagschatten
    let sh = 1.0 - smoothstep(r * 0.92, r * 1.28, length(p - vec2<f32>(0.0, r * 0.13)));
    c = mix(c, vec3<f32>(0.0), sh * 0.75); o = max(o, sh * 0.75);
    // geriffelter Rand und gedrehte Metallkappe
    let body = 1.0 - smoothstep(r - px, r, l);
    let up = -p.y / max(l, 1e-4);
    let ridge = 0.75 + 0.25 * sin(a * 48.0);
    var b = vec3<f32>(0.030, 0.029, 0.028) * ridge * (1.0 + 1.6 * max(up, 0.0));
    let cap = 1.0 - smoothstep(r * 0.74 - px, r * 0.74, l);
    let spin = 0.55 + 0.45 * pow(abs(cos(a - 0.9)), 3.0) + 0.05 * noise(vec2<f32>(l / r * 90.0, 2.0));
    let metal = vec3<f32>(0.36, 0.33, 0.27) * spin * (0.75 + 0.35 * up * l / r);
    b = mix(b, metal, cap);
    let edge = smoothstep(r * 0.70 - px, r * 0.72, l) * cap; b = mix(b, vec3<f32>(0.55, 0.50, 0.42) * (0.6 + 0.5 * up), edge * 0.7);
    // Zeiger
    let d = vec2<f32>(sin(angle), -cos(angle)); let along = dot(p, d); let off = abs(dot(p, vec2<f32>(-d.y, d.x)));
    let hand = (1.0 - smoothstep(r * 0.045, r * 0.045 + px, off)) * step(r * 0.18, along) * (1.0 - smoothstep(r * 0.64, r * 0.64 + px, along));
    b = mix(b, vec3<f32>(0.02), hand);
    return vec4<f32>(mix(c, b, body), max(o, body));
}

@fragment fn bezel(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let h = u.rect.w; let px = 1.0 / h;
    let win = vec2<f32>(u.win) / h; let p = pos.xy / h;                 // Lage im Fenster
    let r0 = u.rect.xy / h; let r1 = (u.rect.xy + u.rect.zw) / h;       // Bildröhre
    let d = tube(pos.xy) / h;
    let g = normalize(vec2<f32>(tube(pos.xy + vec2<f32>(2.0, 0.0)) - tube(pos.xy - vec2<f32>(2.0, 0.0)), tube(pos.xy + vec2<f32>(0.0, 2.0)) - tube(pos.xy - vec2<f32>(0.0, 2.0))) + vec2<f32>(1e-5));

    // Holzgehäuse mit abgerundeter Außenkante
    var c = wood(p);
    let outer = -rbox(p - win * 0.5, win * 0.5, 0.03);
    c *= 0.35 + 0.65 * smoothstep(0.0, 0.020, outer);
    c += vec3<f32>(0.10, 0.06, 0.035) * smoothstep(0.016, 0.0, abs(p.y - 0.012)) * 0.5;
    c *= 1.12 - 0.35 * p.y / win.y;

    // Seitenfelder: links Lautsprecher, rechts Bedienfeld
    let left = p.x < win.x * 0.5;
    let x0 = select(r1.x + 0.050, 0.024, left); let x1 = select(win.x - 0.024, r0.x - 0.050, left);
    let fw = x1 - x0; let mid = vec2<f32>((x0 + x1) * 0.5, win.y * 0.5); let fh = win.y * 0.86;
    if (fw > 0.035) {
        let q = p - mid; let b = rbox(q, vec2<f32>(fw, fh) * 0.5, 0.012);
        // Metallleiste um das Feld
        let trim = 1.0 - smoothstep(0.0, px * 1.5, b - 0.0045);
        c *= 1.0 - 0.5 * (1.0 - smoothstep(0.0, 0.014, b)) * (1.0 - trim);
        c = mix(c, vec3<f32>(0.34, 0.29, 0.20) * (0.55 + 0.55 * smoothstep(0.004, -0.004, q.y / fh * 0.02 + b)), trim);
        let inside = 1.0 - smoothstep(-px, 0.0, b);
        var f = vec3<f32>(0.020, 0.019, 0.018) * (0.85 + 0.3 * noise(p * vec2<f32>(900.0, 900.0)));
        if (left) {
            // Lamellen
            let pitch = 0.0165; let s = fract(p.y / pitch); 
            let lam = smoothstep(0.0, 0.12, s) * (1.0 - smoothstep(0.52, 0.64, s));
            let col = vec3<f32>(0.105, 0.075, 0.048) * (1.35 - 1.1 * s) * (0.85 + 0.3 * fbm(vec2<f32>(p.x * 30.0, floor(p.y / pitch) * 9.0)));
            let cloth = vec3<f32>(0.012, 0.010, 0.008) * (0.6 + 0.8 * hash(floor(p * 700.0)));
            let ins = smoothstep(-0.006, -0.010, b);
            f = mix(f, mix(cloth, col, lam), ins);
        } else {
            let r = min(fw * 0.29, 0.060);
            let k1 = knob(q - vec2<f32>(0.0, -fh * 0.33), r, 0.7, px); f = mix(f, k1.rgb, k1.a);
            let k2 = knob(q - vec2<f32>(0.0, -fh * 0.33 + r * 3.9), r, -1.1, px); f = mix(f, k2.rgb, k2.a);
            // drei kleine Regler
            for (var i = 0; i < 3; i++) {
                let k = knob(q - vec2<f32>(0.0, fh * 0.14 + f32(i) * r * 1.75), r * 0.42, f32(i) * 0.8 - 0.6, px); f = mix(f, k.rgb, k.a);
            }
            // Betriebslampe
            let lp = length(q - vec2<f32>(0.0, fh * 0.44)); 
            f += vec3<f32>(0.55, 0.05, 0.015) * exp(-lp * 95.0) * 0.5;
            f = mix(f, vec3<f32>(1.0, 0.16, 0.05), 1.0 - smoothstep(0.0048, 0.0048 + px, lp));
        }
        // Schatten der oberen Kante
        f *= 0.45 + 0.55 * smoothstep(0.0, 0.018, q.y + fh * 0.5);
        c = mix(c, f, inside);
    }

    // Kunststoffblende um die Röhre: außen gewölbt, innen zum Glas hin abfallend
    let w = 0.034;
    let m = 1.0 - smoothstep(w - px, w, d);
    c *= 1.0 - 0.55 * (1.0 - smoothstep(w, w + 0.022, d + g.y * -0.006)) * (1.0 - m);
    let t = clamp(d / w, 0.0, 1.0);
    let slope = cos(clamp((t - 0.62) / 0.38, -1.0, 1.0) * 1.5708);        // Wulst
    var mold = vec3<f32>(0.028, 0.027, 0.026) * (0.9 + 0.2 * noise(p * 1100.0));
    let innerl = smoothstep(0.62, 0.0, t);                                // Innenfläche: unten hell, oben im Schatten
    mold *= 1.0 + innerl * g.y * 0.85;
    mold += vec3<f32>(0.075, 0.072, 0.068) * pow(max(slope, 0.0), 6.0) * (0.45 - 0.55 * g.y);
    mold *= 0.25 + 0.75 * smoothstep(0.0, 0.16, t);
    c = mix(c, mold, m);
    return vec4<f32>(pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2)), 1.0);
}
