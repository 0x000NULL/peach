/* spritetest (M2/M3): VDP1's sprites composited by VDP2 (ST-013, ST-058 §9-11).

   NBG0   16 colors, 1x1 cells: vdp2test's checkerboard of solid red (code 1) and transparent
          cells; priority 3
   back   dark blue
   sprite type 0 (PR bits 15-14, CC 13-11, DC 10-0), SPCLMD = 1 (RGB dots by bit 15);
          PRISA: register 0 = priority 5, register 1 = priority 2
   A      a polygon in palette code 41h (yellow), register 0: over NBG0, (40,40)-(119,119)
   B      a polygon in palette code 42h (cyan), register 1: under NBG0, so it shows only through
          the transparent cells, (160,40)-(239,119)
   C      an RGB polygon (magenta), priority register 0, (40,140)-(119,199)
   The erase color is 0000h, which VDP2 sees as no sprite (VDP1 manual p.22).
   peach-test/tests/vdp2.rs checks the picture. MIT. */
#include "../vdp1test/vdp1.h"
#include "../vdp2test/vdp2.h"

#define SPCTL V2REG(0xE0)
#define CRAOFB V2REG(0xE6)
#define PRISA V2REG(0xF0)

static int n;

static void quad(u16 pmod, u16 colr, s16 x0, s16 y0, s16 x1, s16 y1)
{
    volatile struct vdp1_cmd *c = VDP1_CMD(n++);
    c->ctrl = CMD_POLYGON;
    c->link = 0;
    c->pmod = pmod;
    c->colr = colr;
    c->srca = 0;
    c->size = 0;
    c->xa = x0;
    c->ya = y0;
    c->xb = x1;
    c->yb = y0;
    c->xc = x1;
    c->yc = y1;
    c->xd = x0;
    c->yd = y1;
    c->grda = 0;
}

static void sys_clip_and_local(void)
{
    volatile struct vdp1_cmd *c = VDP1_CMD(n++);
    c->ctrl = CMD_SYSTEM_CLIP;
    c->link = 0;
    c->xc = 319;
    c->yc = 223;
    c = VDP1_CMD(n++);
    c->ctrl = CMD_LOCAL;
    c->link = 0;
    c->xa = 0;
    c->ya = 0;
}

int main(void)
{
    u32 x, y, i, spin = 0, frames;
    tty_init();
    tty_print("spritetest\n");

    /* VDP2: vdp2test's NBG0 and back screen */
    TVMD = 0x0000;
    RAMCTL = 0x1000; /* color RAM mode 1 */
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;
    VRAM16(0x7FFFE) = RGB(0, 0, 8);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;
    for (i = 0; i < 32; i++) {
        VRAM8(0x2000 + i) = 0x11;
        VRAM8(0x2020 + i) = 0x00;
    }
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16((y * 64 + x) * 2) = (x + y) & 1 ? 0x0101 : 0x0100;
    PNCN(0) = 0x8000;
    MPABN(0) = 0x0000;
    MPCDN(0) = 0x0000;
    CRAM16(0x01) = RGB(31, 0, 0);
    CRAM16(0x41) = RGB(31, 31, 0);
    CRAM16(0x42) = RGB(0, 31, 31);
    CHCTLA = 0x0000;
    PLSZ = 0x0000;
    MPOFN = 0x0000;
    CRAOFA = 0x0000;
    CRAOFB = 0x0000;
    SCXIN0 = 0;
    SCYIN0 = 0;
    ZMXIN0 = 1;
    ZMYIN0 = 1;
    PRINA = 0x0003;
    SPCTL = 0x0020;  /* type 0, SPCLMD = 1 */
    PRISA = 0x0205;  /* register 1 = 2, register 0 = 5 */
    BGON = 0x0001;

    /* VDP1: three polygons over a 0000h erase */
    n = 0;
    sys_clip_and_local();
    quad(PMOD_NONTEXTURED, 0x0041, 40, 40, 119, 119);
    quad(PMOD_NONTEXTURED, 0x4042, 160, 40, 239, 119);
    quad(PMOD_NONTEXTURED, 0xFC1F, 40, 140, 119, 199);
    VDP1_CMD(n)->ctrl = CMD_END;
    VDP1_TVMR = 0;
    VDP1_FBCR = 0;
    VDP1_EWDR = 0;
    VDP1_EWLR = 0;
    VDP1_EWRR = (320 / 8) << 9 | 223;
    VDP1_PTMR = 2;
    TVMD = 0x8000;
    for (frames = 0; frames < 3; frames++) {
        while ((VDP1_EDSR & 2) && ++spin < 4000000)
            ;
        while (!(VDP1_EDSR & 2) && ++spin < 4000000)
            ;
    }
    tty_print((VDP1_EDSR & 2) ? "PASS\n" : "FAILED\n");
    tty_done((VDP1_EDSR & 2) != 0);
    for (;;)
        tty_beat();
    return 0;
}
