#include <cstdlib>
// DVD-Interface (DI) als Gerät: Register 0xCC006000.., Lesen aus dem ISO-Image per DMA, Interrupt 21 (PI_DI).
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <gcrecomp/runtime.h>

using namespace gcrecomp;
extern "C" void gcs_post_event(uint32_t kind);

namespace {
enum { ST_BRK = 1, ST_DEMASK = 2, ST_DEINT = 4, ST_TCMASK = 8, ST_TCINT = 0x10, ST_BRKMASK = 0x20, ST_BRKINT = 0x40 };
uint32_t g_status = 0, g_cover = 0, g_cmd[3] = {}, g_mar = 0, g_len = 0, g_ctrl = 0, g_imm = 0, g_cfg = 0;
int g_log = 0;

void finish() {
    g_ctrl &= ~1u;
    if (g_ctrl & 2) g_len = 0;  // DMA fertig: verbleibende Länge = 0
    g_status |= ST_TCINT;
    gcs_post_event(6);
}

void run_cmd() {
    uint32_t op = g_cmd[0] >> 24;
    bool dma = g_ctrl & 2;
    uint32_t mar = g_mar < 0x80000000u ? (g_mar | 0x80000000u) : g_mar;
    if (g_log++ < 30 || getenv("GC_DI_LOG")) fprintf(stderr, "[DI] cmd=%08X %08X %08X mar=%08X len=%X dma=%d blkstate=%u curblk=%08X drvstate=%u\n", g_cmd[0], g_cmd[1], g_cmd[2], mar, g_len, dma, g_mem.read32(0x8036AB88), g_mem.read32(0x803777E0-0x4e30), g_mem.read32(0x803777E0-0x4e14));
    switch (op) {
    case 0xA8: {  // Read
        uint32_t off = g_cmd[1] << 2, len = g_cmd[2];
        if (len > g_len) len = g_len;
        uint8_t* dst = g_mem.translate(mar);
        size_t n = disc_read(off, dst, len);
        if (n < len) memset(dst + n, 0, len - n);
        break;
    }
    case 0x12: {  // Inquiry
        if (dma) memset(g_mem.translate(mar), 0, g_len < 0x20 ? g_len : 0x20);
        break;
    }
    default:  // Seek, Motor, Audio, RequestError usw.: sofort fertig, Antwort 0
        g_imm = 0;
        break;
    }
    finish();
}
}  // namespace

bool di_r32(uint32_t a, uint32_t* out) {
    if (a < 0xCC006000 || a >= 0xCC006040) return false;
    switch (a - 0xCC006000) {
    case 0x00: *out = g_status; return true;
    case 0x04: *out = g_cover; return true;
    case 0x08: *out = g_cmd[0]; return true;
    case 0x0C: *out = g_cmd[1]; return true;
    case 0x10: *out = g_cmd[2]; return true;
    case 0x14: *out = g_mar; return true;
    case 0x18: *out = g_len; return true;
    case 0x1C: *out = g_ctrl; return true;
    case 0x20: *out = g_imm; return true;
    case 0x24: *out = g_cfg; return true;
    }
    return false;
}

bool di_w32(uint32_t a, uint32_t v) {
    if (a < 0xCC006000 || a >= 0xCC006040) return false;
    switch (a - 0xCC006000) {
    case 0x00:
        g_status = (g_status & ~(ST_BRK | ST_DEMASK | ST_TCMASK | ST_BRKMASK)) | (v & (ST_BRK | ST_DEMASK | ST_TCMASK | ST_BRKMASK));
        g_status &= ~(v & (ST_DEINT | ST_TCINT | ST_BRKINT));  // Write-1-to-clear
        return true;
    case 0x04: g_cover &= ~(v & 2); g_cover = (g_cover & ~4u) | (v & 4); return true;
    case 0x08: g_cmd[0] = v; return true;
    case 0x0C: g_cmd[1] = v; return true;
    case 0x10: g_cmd[2] = v; return true;
    case 0x14: g_mar = v; return true;
    case 0x18: g_len = v; return true;
    case 0x1C: g_ctrl = v; if (v & 1) run_cmd(); return true;
    case 0x20: g_imm = v; return true;
    case 0x24: g_cfg = v; return true;
    }
    return false;
}

bool di_irq_pending() { return (g_status & ST_TCINT) && (g_status & ST_TCMASK); }
