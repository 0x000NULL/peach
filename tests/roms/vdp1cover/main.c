/* vdp1cover (M3): distorted sprites for the quadrangle coverage rule (docs/VDP1.md). Eleven
   shapes, apart from each other, each a distorted sprite of its own one-color 8 x 8 RGB character
   (opaque, end codes off, so every covered pixel is written), drawn at each frame change over an
   erased background inside a 320 x 224 system clip. peach-test/tests/vdp1.rs checks that each
   color's pixels are exactly the rule's set for its shape, clipped. MIT. */
#include "../vdp1test/vdp1.h"

/* Shared with peach-test/tests/vdp1.rs (COVER_SHAPES): the vertices A, B, C, D and the color. */
#define BG 0x9084u /* EWDR: RGB 4,4,4 */

struct shape {
    s16 x[4], y[4];
    u16 color;
};

static const struct shape shapes[] = {
    {{10, 60, 55, 8}, {10, 14, 70, 50}, 0x801Fu},      /* convex */
    {{80, 140, 100, 80}, {10, 40, 30, 80}, 0x83E0u},   /* concave */
    {{160, 220, 220, 160}, {10, 70, 10, 70}, 0xFC00u}, /* bow-tie */
    {{240, 300, 270, 270}, {10, 10, 60, 60}, 0x83FFu}, /* triangle: C = D */
    {{10, 10, 70, 70}, {100, 100, 130, 130}, 0xFFE0u}, /* a line: A = B, C = D */
    {{90, 90, 90, 90}, {100, 100, 100, 100}, 0xFC1Fu}, /* a point */
    {{110, 112, 140, 138}, {95, 95, 200, 200}, 0xC210u}, /* steep sliver */
    {{160, 300, 300, 160}, {100, 102, 103, 101}, 0xFFFFu}, /* shallow sliver */
    {{-20, 25, 30, -10}, {140, 150, 175, 180}, 0xA94Au}, /* off the left edge */
    {{160, 280, 270, 165}, {115, 125, 195, 190}, 0x8210u}, /* large */
    {{290, 340, 330, 280}, {200, 210, 240, 232}, 0xC01Fu}, /* off the bottom-right corner */
};
#define SHAPES (sizeof shapes / sizeof shapes[0])
#define PAT 0x1000u /* one 8 x 8 RGB character per shape, 80h bytes each */

static int failures;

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

static void list(void)
{
    u32 i, k;
    volatile struct vdp1_cmd *c;
    c = VDP1_CMD(0);
    c->ctrl = CMD_SYSTEM_CLIP;
    c->xc = 319;
    c->yc = 223;
    c = VDP1_CMD(1);
    c->ctrl = CMD_LOCAL;
    c->xa = 0;
    c->ya = 0;
    for (i = 0; i < SHAPES; i++) {
        volatile u16 *pat = (volatile u16 *)VDP1_VRAM_AT(PAT + 0x80 * i);
        for (k = 0; k < 64; k++)
            pat[k] = shapes[i].color;
        c = VDP1_CMD(2 + i);
        c->ctrl = CMD_DISTORTED;
        c->link = 0;
        c->pmod = PMOD_COLOR(5) | PMOD_ECD | PMOD_SPD;
        c->colr = 0;
        c->srca = (PAT + 0x80 * i) / 8;
        c->size = 1 << 8 | 8;
        c->xa = shapes[i].x[0];
        c->ya = shapes[i].y[0];
        c->xb = shapes[i].x[1];
        c->yb = shapes[i].y[1];
        c->xc = shapes[i].x[2];
        c->yc = shapes[i].y[2];
        c->xd = shapes[i].x[3];
        c->yd = shapes[i].y[3];
        c->grda = 0;
    }
    VDP1_CMD(2 + SHAPES)->ctrl = CMD_END;
}

int main(void)
{
    u32 spin = 0, frames;
    tty_init();
    tty_print("vdp1cover\n");
    list();
    VDP1_TVMR = 0; /* normal: 16 bits, 512 x 256 */
    VDP1_FBCR = 0; /* 1-cycle mode */
    VDP1_EWDR = BG;
    VDP1_EWLR = 0;
    VDP1_EWRR = (320 / 8) << 9 | 223;
    VDP1_PTMR = 2; /* draw at each frame change */
    for (frames = 0; frames < 3; frames++) {
        while ((VDP1_EDSR & 2) && ++spin < 4000000)
            ;
        while (!(VDP1_EDSR & 2) && ++spin < 4000000)
            ;
    }
    check("end bit fetched", VDP1_EDSR & 2, 2);
    check("copr at the end table", VDP1_COPR, (u32)(0x20 * (2 + SHAPES)) / 8);
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
