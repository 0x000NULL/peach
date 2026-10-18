/* vdp1test (M3, pulled forward): a VDP1 command list with every part (normal sprites in the
   RGB, 16-color bank, lookup table and 256-color modes, a scaled and a distorted sprite, a
   polygon, a line, a polyline, a Gouraud polygon, a user-clipped polygon, a half-transparent
   polygon), drawn automatically at each frame change (PTMR = 10b, p45) over an erased
   background (1-cycle mode, p38-39). The program waits for the end bit to be fetched (EDSR
   CEF, p52); peach-test/tests/vdp1.rs checks the pixels. MIT. */
#include "vdp1.h"

/* The colors and patterns are shared with peach-test/tests/vdp1.rs. */
#define BG 0x9084u /* EWDR: RGB 4,4,4 */
#define RED 0x801Fu
#define GREEN 0x83E0u
#define BLUE 0xFC00u
#define WHITE 0xFFFFu
#define GREY 0xC210u /* RGB 16,16,16 */

#define RGB_PAT 0x1000u  /* 16 x 8, 16 bits */
#define BANK_PAT 0x1200u /* 16 x 8, 4 bits */
#define LUT 0x1300u
#define LUT_PAT 0x1340u /* 8 x 8, 4 bits */
#define BYTE_PAT 0x1400u /* 8 x 8, 8 bits */
#define GOURAUD 0x1500u

static int failures;
static int n;

static void check(const char *what, u32 got, u32 want)
{
    if (got == want)
        return;
    failures++;
    tty_print("FAIL ");
    tty_print(what);
    tty_print(" got ");
    tty_hex(got);
    tty_print(" want ");
    tty_hex(want);
    tty_print("\n");
}

static void put(u16 ctrl, u16 pmod, u16 colr, u16 srca, u16 size, s16 xa, s16 ya, s16 xb, s16 yb, s16 xc, s16 yc,
                s16 xd, s16 yd, u16 grda)
{
    volatile struct vdp1_cmd *c = VDP1_CMD(n++);
    c->ctrl = ctrl;
    c->link = 0;
    c->pmod = pmod;
    c->colr = colr;
    c->srca = srca;
    c->size = size;
    c->xa = xa;
    c->ya = ya;
    c->xb = xb;
    c->yb = yb;
    c->xc = xc;
    c->yc = yc;
    c->xd = xd;
    c->yd = yd;
    c->grda = grda;
}

static void quad(u16 ctrl, u16 pmod, u16 colr, s16 x0, s16 y0, s16 x1, s16 y1, u16 grda)
{
    put(ctrl, pmod, colr, 0, 0, x0, y0, x1, y0, x1, y1, x0, y1, grda);
}

static void patterns(void)
{
    u32 x, y;
    volatile u16 *rgb = (volatile u16 *)VDP1_VRAM_AT(RGB_PAT);
    volatile u8 *bank = (volatile u8 *)VDP1_VRAM_AT(BANK_PAT);
    volatile u16 *lut = (volatile u16 *)VDP1_VRAM_AT(LUT);
    volatile u8 *lutpat = (volatile u8 *)VDP1_VRAM_AT(LUT_PAT);
    volatile u8 *bytes = (volatile u8 *)VDP1_VRAM_AT(BYTE_PAT);
    volatile u16 *gour = (volatile u16 *)VDP1_VRAM_AT(GOURAUD);
    for (y = 0; y < 8; y++)
        for (x = 0; x < 16; x++)
            rgb[16 * y + x] = 0x8000 | (2 * x) | (4 * y) << 5 | (x + y) << 10;
    /* 4-bit texels 1..14: never transparent (0) nor the end code (F) */
    for (y = 0; y < 8; y++)
        for (x = 0; x < 16; x += 2)
            bank[8 * y + x / 2] = ((x + y) % 14 + 1) << 4 | ((x + 1 + y) % 14 + 1);
    for (x = 0; x < 16; x++)
        lut[x] = 0x8000 | x << 10 | (15 - x);
    for (y = 0; y < 8; y++)
        for (x = 0; x < 8; x += 2)
            lutpat[4 * y + x / 2] = ((x + y) % 14 + 1) << 4 | ((x + 1 + y) % 14 + 1);
    for (y = 0; y < 8; y++)
        for (x = 0; x < 8; x++)
            bytes[8 * y + x] = 0x80 + x + 8 * y;
    /* Gouraud (p64): A neutral, B red +0Fh, C neutral, D blue +0Fh */
    gour[0] = 0x10 << 10 | 0x10 << 5 | 0x10;
    gour[1] = 0x10 << 10 | 0x10 << 5 | 0x1F;
    gour[2] = 0x10 << 10 | 0x10 << 5 | 0x10;
    gour[3] = 0x1F << 10 | 0x10 << 5 | 0x10;
}

static void list(void)
{
    const u16 nt = PMOD_NONTEXTURED;
    n = 0;
    put(CMD_SYSTEM_CLIP, 0, 0, 0, 0, 0, 0, 0, 0, 319, 223, 0, 0, 0);
    put(CMD_LOCAL, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    quad(CMD_POLYGON, nt, RED, 10, 10, 49, 29, 0);
    put(CMD_NORMAL, PMOD_COLOR(5), 0, RGB_PAT / 8, 2 << 8 | 8, 60, 10, 0, 0, 0, 0, 0, 0, 0);
    put(CMD_NORMAL, PMOD_COLOR(0), 0x0100, BANK_PAT / 8, 2 << 8 | 8, 90, 10, 0, 0, 0, 0, 0, 0, 0);
    put(CMD_NORMAL, PMOD_COLOR(1), LUT / 8, LUT_PAT / 8, 1 << 8 | 8, 120, 10, 0, 0, 0, 0, 0, 0, 0);
    put(CMD_NORMAL, PMOD_COLOR(4), 0x0200, BYTE_PAT / 8, 1 << 8 | 8, 140, 10, 0, 0, 0, 0, 0, 0, 0);
    put(CMD_SCALED, PMOD_COLOR(5), 0, RGB_PAT / 8, 2 << 8 | 8, 60, 40, 0, 0, 91, 55, 0, 0, 0);
    put(CMD_DISTORTED, PMOD_COLOR(5), 0, RGB_PAT / 8, 2 << 8 | 8, 200, 10, 215, 25, 208, 33, 193, 18, 0);
    put(CMD_LINE, nt, WHITE, 0, 0, 10, 60, 100, 90, 0, 0, 0, 0, 0);
    quad(CMD_POLYLINE, nt, GREEN, 110, 60, 150, 90, 0);
    quad(CMD_POLYGON, nt | 4, GREY, 10, 100, 73, 163, GOURAUD / 8);
    put(CMD_USER_CLIP, 0, 0, 0, 0, 200, 100, 0, 0, 239, 139, 0, 0, 0);
    quad(CMD_POLYGON, nt | PMOD_CLIP, BLUE, 180, 80, 259, 159, 0);
    quad(CMD_POLYGON, nt | 3, BLUE, 30, 20, 69, 39, 0);
    VDP1_CMD(n)->ctrl = CMD_END;
}

int main(void)
{
    u32 spin = 0, frames;
    tty_init();
    tty_print("vdp1test\n");
    check("version", VDP1_MODR >> 12, 1);
    patterns();
    list();
    VDP1_TVMR = 0;    /* normal: 16 bits, 512 x 256 */
    VDP1_FBCR = 0;    /* 1-cycle mode */
    VDP1_EWDR = BG;
    VDP1_EWLR = 0;
    VDP1_EWRR = (320 / 8) << 9 | 223;
    VDP1_PTMR = 2;    /* draw at each frame change */
    /* two frames: both buffers erased and drawn */
    for (frames = 0; frames < 3; frames++) {
        while ((VDP1_EDSR & 2) && ++spin < 4000000)
            ;
        while (!(VDP1_EDSR & 2) && ++spin < 4000000)
            ;
    }
    check("end bit fetched", VDP1_EDSR & 2, 2);
    check("copr at the end table", VDP1_COPR, (u32)(0x20 * n) / 8);
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
