#!/usr/bin/env python3
"""Zeichnet das App-Symbol: ein goldener Ring als aufgehende Sonne über drei Bergketten (für die drei Zeitalter).
make_icon.py <Ausgabe.icns> [Vorschau.png]   (benötigt numpy und Pillow, dazu iconutil von macOS)"""
import os, subprocess, sys, tempfile
import numpy as np
from PIL import Image, ImageFilter

N, SS = 1024, 2                  # Zielgröße, Überabtastung
M = N * SS
Y, X = np.mgrid[0:M, 0:M].astype(np.float32); X = (X + .5) / SS; Y = (Y + .5) / SS   # in Pixeln der 1024er-Fläche
CX, CY = 512., 452.              # Mitte des Rings
rgb = lambda h: np.array([(h >> 16 & 255), (h >> 8 & 255), (h & 255)], np.float32) / 255
lerp = lambda a, b, t: a + (b - a) * t[..., None]
smooth = lambda a, b, x: (lambda t: t * t * (3 - 2 * t))(np.clip((x - a) / (b - a), 0, 1))
unit = lambda v: v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-9)

def sky():
    t = (Y - 100) / 824
    c = lerp(rgb(0x0A1230), rgb(0x1D2C5E), smooth(0, .45, t)); c = lerp(c, rgb(0x8A4A58), smooth(.35, .68, t)); c = lerp(c, rgb(0xF2A65A), smooth(.58, .80, t))
    r = np.hypot(X - CX, Y - CY)
    c = c + rgb(0xFFB24D) * (.55 * np.exp(-(np.abs(r - 232) / 70) ** 1.3))[..., None]    # Schein um den Ring
    c = c + rgb(0xFFD58A) * (.30 * np.exp(-(r / 210) ** 2))[..., None]
    rng = np.random.default_rng(3)                                                          # Sterne im oberen Teil
    for x, y, s in zip(rng.uniform(120, 904, 60), rng.uniform(115, 420, 60), rng.uniform(.7, 1.9, 60)):
        if abs(np.hypot(x - CX, y - CY)) < 300: continue
        x0, y0 = int((x - 12) * SS), int((y - 12) * SS); w = slice(max(y0, 0), y0 + 24 * SS), slice(max(x0, 0), x0 + 24 * SS)
        c[w] += (np.exp(-((X[w] - x) ** 2 + (Y[w] - y) ** 2) / (2 * s * s)) * .8 * (1 - y / 480))[..., None]
    return c

def ridge(base, amp, seed, peaks):
    """Höhenlinie: Gipfel als Dreiecke, dazu feine Zacken"""
    x = X[0]; rng = np.random.default_rng(seed); h = np.zeros_like(x)
    for px, ph, pw in peaks: h = np.maximum(h, ph * np.clip(1 - np.abs(x - px) / pw, 0, 1) ** 1.12)
    for f, a in ((46, .10), (21, .05), (9, .022)):
        k = np.arange(0, N + 2 * f, f); h = h + amp * a * np.interp(x, k, rng.uniform(-1, 1, len(k)))
    return base - h

def mountains(c):
    layers = [(735, 150, 5, [(215, 150, 210), (420, 85, 170), (640, 105, 190), (835, 175, 220)], 0xC9705A, 0xF0A868),
              (800, 150, 8, [(120, 150, 200), (350, 130, 190), (590, 75, 170), (760, 120, 170), (930, 170, 190)], 0x5B3A5C, 0xA85F62),
              (880, 160, 13, [(180, 130, 230), (470, 165, 250), (720, 90, 190), (900, 160, 210)], 0x0D1431, 0x2C2A52)]
    for base, amp, seed, peaks, top, bottom in layers:
        line = ridge(base, amp, seed, peaks)[None, :]; d = Y - line
        col = lerp(rgb(top), rgb(bottom), np.clip(d / 210, 0, 1))
        glow = np.exp(-np.clip(d, 0, None) / 5) * np.exp(-((X - CX) / 260) ** 2) * .55        # Licht auf dem Grat
        c = lerp(c, col + rgb(0xFFC070) * glow[..., None], np.clip(d * SS + .5, 0, 1))
    return c

def ring(c):
    """Ringband als Abstandsfeld, Schnitt per Sphere Tracing; Gold spiegelt eine einfache Umgebung"""
    R, half, thick, rnd = 1.0, .17, .012, .062; scale = 236.
    a, b = np.radians(66), np.radians(-24)        # Neigung zum Betrachter, Drehung in der Bildebene
    rx = np.array([[1, 0, 0], [0, np.cos(a), -np.sin(a)], [0, np.sin(a), np.cos(a)]]); rz = np.array([[np.cos(b), -np.sin(b), 0], [np.sin(b), np.cos(b), 0], [0, 0, 1]])
    W = (rz @ rx).astype(np.float32)              # Ring -> Welt; Achse des Rings ist y
    def sdf(p):
        q0 = np.abs(np.hypot(p[..., 0], p[..., 2]) - R) - thick; q1 = np.abs(p[..., 1]) - half
        return np.hypot(np.maximum(q0, 0), np.maximum(q1, 0)) + np.minimum(np.maximum(q0, q1), 0) - rnd
    idx = np.flatnonzero(np.hypot(X - CX, Y - CY).ravel() < 330)
    o = np.stack([(X.ravel()[idx] - CX) / scale, -(Y.ravel()[idx] - CY) / scale, np.full(len(idx), 3, np.float32)], -1)
    dW = np.array([0, 0, -1], np.float32); p = o @ W; d = dW @ W
    t = np.zeros(len(idx), np.float32); near = np.full(len(idx), 9, np.float32); live = np.arange(len(idx))
    for _ in range(90):
        s = sdf(p[live] + t[live, None] * d); near[live] = np.minimum(near[live], s); t[live] += s * .95
        live = live[(s > 4e-4) & (t[live] < 5)]
        if not len(live): break
    hit = near < 1.2e-3; q = p[hit] + t[hit, None] * d; e = 1.5e-3
    n = unit(np.stack([sdf(q + e * v) - sdf(q - e * v) for v in np.eye(3, dtype=np.float32)], -1)) @ W.T
    pos = q @ W.T; v = np.array([0, 0, 1], np.float32); r = 2 * (n @ v)[:, None] * n - v
    env = lerp(rgb(0x3A1808), rgb(0xB8651C), smooth(-1, -.15, r[:, 1])); env = lerp(env, rgb(0xFFD98C) * 1.15, smooth(-.35, .12, r[:, 1])); env = lerp(env, rgb(0x7A4414), smooth(.12, .62, r[:, 1]))
    box = lambda l, w: np.exp(-(1 - np.clip(r @ unit(np.array(l, np.float32)), -1, 1)) / w)[:, None]
    fres = (1 - np.clip(n @ v, 0, 1))[:, None] ** 4
    col = env * .92 + rgb(0xFFF3D0) * (1.25 * box((-.55, .75, .5), .035) + .55 * box((.8, .25, .5), .03)) + rgb(0xFF9A3C) * (.45 * box((.1, -.8, .5), .10)) + rgb(0xFFE0A0) * fres * .5
    inner = ((pos @ W)[:, [0, 2]] * (n @ W)[:, [0, 2]]).sum(-1) < 0                          # Innenseite: von der Glut beleuchtet
    col = np.where(inner[:, None], col * .72 + rgb(0xFF7A22) * .16, col)
    out = c.reshape(-1, 3); out[idx[hit]] = col
    return out.reshape(c.shape)

def shape():
    """Fläche des macOS-Symbolrasters: 824 Punkte breit, stetig gerundete Ecken"""
    q = np.maximum(np.stack([np.abs(X - 512), np.abs(Y - 512)]) - (412 - 192), 0)
    return np.clip((192 - (q[0] ** 2.3 + q[1] ** 2.3) ** (1 / 2.3)) * SS + .5, 0, 1)

def render():
    c = mountains(ring(sky())); m = shape()
    c = c * (1 - .28 * smooth(330, 600, np.hypot(X - 512, Y - 480)))[..., None]
    c = np.clip(c, 0, None); c = np.where(c > .8, .8 + .2 * np.tanh((c - .8) / .2), c)       # helle Stellen weich begrenzen
    art = Image.fromarray((np.dstack([c, m]) * 255 + .5).clip(0, 255).astype(np.uint8), 'RGBA').resize((N, N), Image.LANCZOS)
    sh = Image.new('RGBA', (N, N)); sh.paste((0, 0, 0, 90), (0, 10), art.getchannel('A').point(lambda v: v and 255 if v > 127 else 0)); sh = sh.filter(ImageFilter.GaussianBlur(11))
    return Image.alpha_composite(sh, art)

if __name__ == '__main__':
    im = render()
    if len(sys.argv) > 2: im.save(sys.argv[2])
    with tempfile.TemporaryDirectory() as t:
        d = os.path.join(t, 'AppIcon.iconset'); os.mkdir(d)
        for s in (16, 32, 128, 256, 512):
            im.resize((s, s), Image.LANCZOS).save(f'{d}/icon_{s}x{s}.png'); im.resize((2 * s, 2 * s), Image.LANCZOS).save(f'{d}/icon_{s}x{s}@2x.png')
        subprocess.run(['iconutil', '-c', 'icns', d, '-o', sys.argv[1]], check=True)
