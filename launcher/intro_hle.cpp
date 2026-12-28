// "Intro überspringen": Der Vorspann (THX, New Line) ist der Film LOGO. Das Spiel führt ihn in einer Tabelle (0x8029B0F8) als
// nicht abbrechbar, Tasten wirken deshalb nicht. Hier wird die Abbruchfunktion des Spiels direkt gerufen, sobald er läuft.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <gcrecomp/runtime.h>

using namespace gcrecomp;
extern "C" uint32_t gcskip_intro();              // Einstellung, gcsched/src/ui.rs

namespace {
constexpr uint32_t MOVIE = 0x803471D0 + 0x10;    // Filmabspieler: +0 belegt, +0xC0 Zustand (0 aus, 1-3 laden, 4 läuft, 5 blendet aus), +0x115 Name
constexpr uint32_t MOVIE_ABORT = 0x80130E2C;     // ruft das Spiel, wenn bei einem abbrechbaren Film eine Taste gedrückt wird

bool is_logo() {
    for (int i = 0; i < 5; i++) if ((g_mem.read8(MOVIE + 0x115 + i) & ~0x20) != "LOGO"[i]) return false;
    return true;
}

// Das Spiel zeichnet jeden Film 512x512 ab der oberen Kante (Lage und Größe in Einheiten zu 512 Pixeln), das Bild hat aber nur 464 Zeilen:
// Der Film säße 24 Zeilen zu tief, unten abgeschnitten und in die Länge gezogen. Mit 464/512 Höhe füllt er das Bild genau.
void fit_movie() {
    constexpr uint32_t HEIGHT = MOVIE + 0xB8, CHANGED = MOVIE + 0xA8; constexpr float FULL = 1.0f, FIT = 464.0f / 512.0f;
    uint32_t full, fit; memcpy(&full, &FULL, 4); memcpy(&fit, &FIT, 4);
    if (g_mem.read32(HEIGHT) != full) return;
    g_mem.write32(HEIGHT, fit); g_mem.write8(CHANGED, 1);
}
}  // namespace

/// Je Bild aus dem Spieltakt (save_hle.cpp)
void intro_tick(PPCContext* ctx, int n) {
    fit_movie();
    static bool done = false;
    uint32_t st = g_mem.read32(MOVIE + 0xC0);
    static const bool log = getenv("GC_MOVIELOG");
    static uint32_t last = 0; if (log && st != last) fprintf(stderr, "[FILM] Takt %d: Zustand %u, Logo %d\n", n, st, is_logo()); last = st;
    if (done || st != 4 || !is_logo()) return;
    done = true;
    if (!gcskip_intro()) return;
    PPCContext c = *ctx; c.r[1] = (c.r[1] - 0x400u) & ~15u;
    g_func_table.call(MOVIE_ABORT, &c, &g_mem);
}
