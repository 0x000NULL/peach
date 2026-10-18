/* rotatetest: RBG0 as a rotated floor in perspective and NBG0 with line scroll, set up from the
   VDP2 User's Manual (ST-058) alone. peach-test/tests/vdp2.rs computes the expected pixels from
   this setup:

   back screen  dark blue, one color (VRAM 7FFFEh)
   RBG0  rotation parameter A (table at 7E000h): 16 colors, 1x1 cells, 1-word names; planes
         A-P all page 10h (20000h), a checkerboard of 32-dot squares, character 1 (color 1,
         yellow) and character 2 (color 2, grey); priority 3. The parameters turn the screen
         30 degrees (A = E = cos, D = -B = sin = 1/2, cos = 887/1024) with Xst = -160,
         Yst = -256, dX = 1, every other start, increment, viewpoint and center 0,
         Mx = My = 1024. Per-line coefficients (2 words, mode 0: kx = ky, at 40000h) give
         k = (64 << 16) / (V - 48) from line 56; lines 0-55 have the MSB set (transparent).
         So from line 56: X = k(cos(H - 160) + 128) + 1024, Y = k((H - 160) / 2 - 256 cos) + 1024
         (§6.1 p.147).
   NBG0  16 colors, 1x1 cells, 1-word names; 8-dot vertical stripes, character 3000h (color
         11h) and 3001h (color 12h), palette 1; page at 70000h, characters at 60000h; priority 1;
         line scroll each line (table at 7C000h): dot x of line L shows map dot x + tri(L),
         tri(L) = L mod 16 for L mod 16 < 8, else 16 - L mod 16. It shows where RBG0 is transparent (lines 0-55).

   The program reports PASS once the screen is set up. MIT. */
#include "rot.h"

/* n / d by shift and subtract (no libgcc here, so no shifts by a variable count either) */
static u32 udiv(u32 n, u32 d)
{
    u32 q = 0, r = 0, bit;
    for (bit = 0x80000000u; bit; bit >>= 1) {
        r <<= 1;
        if (n & bit)
            r |= 1;
        if (r >= d) {
            r -= d;
            q |= bit;
        }
    }
    return q;
}

#define PARAM 0x7E000
#define COS 887u /* cos 30 degrees in 1/1024ths */

int main(void)
{
    u32 x, y, i;
    tty_init();
    tty_print("rotatetest\n");

    TVMD = 0x0000; /* display off while setting up (p.16) */
    /* color RAM mode 1; VRAM-A and -B partitioned; A0: RBG0 characters, A1: RBG0 names (p.149) */
    RAMCTL = 0x130B;
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;
    VRAM16(0x7FFFE) = RGB(0, 0, 8);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;

    /* RBG0's characters 1 and 2 (20h each, solid) and its page at 20000h */
    for (i = 0; i < 32; i++) {
        VRAM8(0x20 + i) = 0x11;
        VRAM8(0x40 + i) = 0x22;
    }
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16(0x20000 + (y * 64 + x) * 2) = ((x >> 2) + (y >> 2)) & 1 ? 2 : 1;
    CRAM16(0x01) = RGB(31, 24, 0);
    CRAM16(0x02) = RGB(8, 8, 8);
    CHCTLB = 0x0000; /* RBG0: 16 colors, cells, 1x1 */
    PNCR = 0x8000;
    PLSZ = 0x0000; /* parameter A: 1x1-page planes, the area repeats */
    MPOFR = 0x0000;
    for (i = 0; i < 8; i++)
        MPRA(i) = 0x1010;

    /* rotation parameter A's table (Fig 6.3 p.156; values 16.16, Fig 6.2) */
    VRAM32(PARAM + 0x00) = (u32)-(160 << 16); /* Xst */
    VRAM32(PARAM + 0x04) = (u32)-(256 << 16); /* Yst */
    VRAM32(PARAM + 0x08) = 0;                 /* Zst */
    VRAM32(PARAM + 0x0C) = 0;                 /* dXst */
    VRAM32(PARAM + 0x10) = 0;                 /* dYst */
    VRAM32(PARAM + 0x14) = 1 << 16;           /* dX */
    VRAM32(PARAM + 0x18) = 0;                 /* dY */
    VRAM32(PARAM + 0x1C) = COS << 6;          /* A */
    VRAM32(PARAM + 0x20) = (u32)-(512 << 6);  /* B */
    VRAM32(PARAM + 0x24) = 0;                 /* C */
    VRAM32(PARAM + 0x28) = 512 << 6;          /* D */
    VRAM32(PARAM + 0x2C) = COS << 6;          /* E */
    VRAM32(PARAM + 0x30) = 0;                 /* F */
    for (i = 0x34; i < 0x44; i += 2)
        VRAM16(PARAM + i) = 0; /* viewpoint and center */
    VRAM32(PARAM + 0x44) = 1024 << 16; /* Mx */
    VRAM32(PARAM + 0x48) = 1024 << 16; /* My */
    VRAM32(PARAM + 0x4C) = 1 << 16;    /* kx (the coefficients replace it) */
    VRAM32(PARAM + 0x50) = 1 << 16;    /* ky */
    VRAM32(PARAM + 0x54) = 0;          /* KAst */
    VRAM32(PARAM + 0x58) = 1 << 16;    /* dKAst: one coefficient a line */
    VRAM32(PARAM + 0x5C) = 0;          /* dKAx */
    RPTAU = 0x0003; /* lead = 3F000h * 2 (p.159) */
    RPTAL = 0xF000;
    RPMD = 0x0000;

    /* coefficients: 2 words at 40000h (KTAOF 1: 1 * 40000h + KAst * 4, p.170) */
    for (y = 0; y < 256; y++)
        VRAM32(0x40000 + 4 * y) = y < 56 ? 0x80000000u : udiv(64u << 16, y - 48);
    KTAOF = 0x0001;
    KTCTL = 0x0001; /* A: table on, 2 words, mode 0 (kx and ky) */
    PRIR = 0x0003;

    /* NBG0: characters 3000h and 3001h at 60000h (supplement character bits 14-10 = 12),
       page at 70000h (map value 38h), palette 1 */
    for (i = 0; i < 32; i++) {
        VRAM8(0x60000 + i) = 0x11;
        VRAM8(0x60020 + i) = 0x22;
    }
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16(0x70000 + (y * 64 + x) * 2) = 0x1000 | (x & 1);
    CRAM16(0x11) = RGB(12, 20, 31);
    CRAM16(0x12) = RGB(28, 28, 31);
    CHCTLA = 0x0000;
    PNCN(0) = 0x8000 | 12;
    MPABN(0) = 0x3838;
    MPCDN(0) = 0x3838;
    MPOFN = 0x0000;
    CRAOFA = 0x0000;
    SCXIN0 = 0;
    SCYIN0 = 0;
    ZMXIN0 = 1;
    ZMYIN0 = 1;
    PRINA = 0x0001;
    /* the line scroll table: horizontal scroll only, each line (Fig 5.5 p.133) */
    for (y = 0; y < 256; y++) {
        u32 t = y & 15;
        VRAM32(0x7C000 + 4 * y) = (t < 8 ? t : 16 - t) << 16;
    }
    LSTA0U = 0x0003; /* 3E000h * 2 (p.140) */
    LSTA0L = 0xE000;
    SCRCTL = 0x0002;

    BGON = 0x0011;
    TVMD = 0x8000; /* display on, 320 x 224, non-interlace */

    tty_print("PASS\n");
    tty_done(1);
    for (;;)
        tty_beat();
    return 0;
}
