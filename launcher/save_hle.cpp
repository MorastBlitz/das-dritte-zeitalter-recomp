// Speichern an beliebiger Stelle: stößt den Speichervorgang des Spiels an, ohne dass die Figur an einem Speicherpunkt steht.
// Das Spiel sichert die genaue Lage der Figur (64-Byte-Matrix) und stellt sie beim Laden wieder her. Zusätzlich merkt es sich die
// Nummer eines Speicherpunkts: Von ihm kommen der Name in der Liste und beim Laden die Umgebung (Nebel, Licht). Ohne Nummer fehlt beides.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <gcrecomp/runtime.h>

using namespace gcrecomp;
namespace ta { void func_800EC074(PPCContext*, Memory*); }   // Spieltakt: ein Aufruf je Bild
void intro_tick(PPCContext* ctx, int n);                     // intro_hle.cpp
extern "C" uint32_t gcsave_tick(uint32_t state);             // gcsched/src/save.rs

namespace {
enum { NO_WORLD = 0, READY = 1, FIGHT = 2, SCENE = 3, BUSY = 4 };
constexpr uint32_t MGR = 0x802B1630;              // GameDataStorage (Singleton); +4 laufender Vorgang, +0x24/+0x28 Zustand jetzt/gleich, +0x2C Wartezustand
constexpr uint32_t MGR_VTABLE = 0x8028B084;
constexpr uint32_t MGR_POINT = MGR + 0x12C8;      // Nummer des Speicherpunkts
constexpr uint32_t MODE = 0x802E9D50;             // Zeiger auf den Spielmodus: Erkunden, Kampf vorbereiten (802EA060), Kampfphasen (80372xxx)
constexpr uint32_t EXPLORE = 0x802EA040;
constexpr uint32_t CONTROL = 0x802E9D74;          // zwei Bytes: Steuerung von Figur und Kamera frei (0 bei Texten und Menüs)
constexpr uint32_t NO_LETTERBOX = 0x8037242C;     // 0 = Kinobalken, also Zwischensequenz
constexpr uint32_t OBJECTS = 0x803777E0 - 0x586C; // Liste der Objekte im Gebiet: +0x30 Lage, +0x60 nächstes, +0x74 Nummer, +0x144 Name

bool in_ram(uint32_t p) { return p >= 0x80000000u && p < 0x817FF000u && !(p & 3); }

uint32_t guest(PPCContext* ctx, uint32_t fn, uint32_t r3 = 0, uint32_t r4 = 0, uint32_t r5 = 0) {
    PPCContext c = *ctx; c.r[1] = (c.r[1] - 0x400u) & ~15u; c.r[3] = r3; c.r[4] = r4; c.r[5] = r5;
    g_func_table.call(fn, &c, &g_mem);
    return c.r[3];
}
uint32_t player(PPCContext* ctx) { return guest(ctx, 0x80084D7C); }

uint32_t state(PPCContext* ctx) {
    if (g_mem.read32(MGR) != MGR_VTABLE || (int32_t)guest(ctx, 0x800BB044) < 0 || !in_ram(player(ctx))) return NO_WORLD;   // kein Gebiet geladen
    uint32_t st = g_mem.read32(MGR + 0x24);
    if (g_mem.read32(MGR + 4) || st != g_mem.read32(MGR + 0x28) || g_mem.read32(MGR + 0x2C) || (st != 2 && st != 3)) return BUSY;   // 2/3 = außerhalb/an einem Speicherpunkt
    if (g_mem.read32(MODE) != EXPLORE) return FIGHT;
    // Zwischen zwei Szenen gibt es kurze Lücken: erst nach einer Sekunde ohne Unterbrechung gilt die Lage als ruhig
    static int calm = 0; calm = g_mem.read16(CONTROL) == 0x0101 && g_mem.read8(NO_LETTERBOX) ? calm + 1 : 0;
    return calm >= 60 ? READY : SCENE;
}

// Speicherpunkt für Name und Umgebung: der zuletzt besuchte, sonst der erste dieses Gebiets (0 = Gebiet ohne Speicherpunkte).
// Nicht der nächstgelegene: Der kann zu einem späteren Abschnitt mit anderer Umgebung gehören.
uint32_t save_point() {
    uint32_t last = g_mem.read32(MGR_POINT), first = 0, p = g_mem.read32(OBJECTS);
    for (int n = 0; in_ram(p) && n < 4000; n++, p = g_mem.read32(p + 0x60)) {
        if (g_mem.read32(p + 0x144) != 0x53617665u || g_mem.read8(p + 0x148) != '_') continue;   // "Save_..."
        uint32_t id = g_mem.read32(p + 0x74);
        if (id == last) return last;
        if (!first || id < first) first = id;
    }
    return first;
}

// GC_TELEPORT="Takt:x:y:z,...": Figur versetzen (Testhilfe)
void teleport(PPCContext* ctx, int n) {
    static const char* const tp = getenv("GC_TELEPORT");
    for (const char* t = tp; t; t = strchr(t, ',') ? strchr(t, ',') + 1 : nullptr) {
        int at; float v[3];
        if (sscanf(t, "%d:%f:%f:%f", &at, &v[0], &v[1], &v[2]) != 4 || at != n) continue;
        uint32_t me = player(ctx), m = ((ctx->r[1] - 0x200u) & ~15u);
        for (int i = 0; i < 16; i++) g_mem.write32(m + 4 * i, g_mem.read32(me + 4 * i));
        for (int i = 0; i < 3; i++) { uint32_t b; memcpy(&b, &v[i], 4); g_mem.write32(m + 0x30 + 4 * i, b); }
        guest(ctx, 0x8003C480, me, m, 1);
    }
}

void game_tick(PPCContext* ctx, Memory* mem) {
    static int n = 0, waiting = getenv("GC_SAVEAT") ? atoi(getenv("GC_SAVEAT")) : 0;   // GC_SAVEAT=<Takt>: ab dann bei erster Gelegenheit speichern (Testhilfe)
    static const bool log = getenv("GC_SAVELOG");
    n++; intro_tick(ctx, n); teleport(ctx, n);
    uint32_t st = state(ctx);
    static uint32_t last = ~0u; if (log && st != last) fprintf(stderr, "[SAVE] Takt %d: %u (Manager %02X)\n", n, st, g_mem.read32(MGR + 0x24)); last = st;
    bool go = gcsave_tick(st); if (waiting && n >= waiting && st == READY) { go = true; waiting = 0; }
    if (go) {
        g_mem.write32(MGR_POINT, save_point());
        fprintf(stderr, "[SAVE] Speichern ausgelöst (Takt %d, Speicherpunkt %X)\n", n, g_mem.read32(MGR_POINT));
        guest(ctx, g_mem.read32(MGR_VTABLE + 0x20), MGR);   // wie kStateSavePoint_PREPFORSAVE
    }
    ta::func_800EC074(ctx, mem);
}
}  // namespace

void save_install() { g_func_table.register_func(0x800EC074, game_tick); }
