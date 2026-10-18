/* vdp2zoom: quarter-reduction and mosaic, set up from the VDP2 User's Manual (ST-058) alone.
   peach-test/tests/vdp2.rs checks pixels of the picture against this setup:

   back screen  black
   NBG0  16 colors, 1x1 cells, reducible to 1/4 (ZMCTL N0ZMQT, p.129), horizontal coordinate
         increment 4 (every fourth dot, p.128); cell column c shows color (c & 7) + 1, of
         palette 0 on page 0 and palette 1 on page 1. Its map is 2 x 4 planes (Fig 4.16, p.85):
         NBG0's planes on page 0, NBG2's map registers (page 1) below them. Scrolled down 912
         lines, so lines 0-111 show page 0 and lines 112-223 page 1. Priority 2.
   NBG2  on, priority 3, page 1 at increment 1: NBG0's quarter-reduction leaves it no time and
         it is not shown (Table 5.2, p.130)
   NBG1  16 colors, 1x1 cells; transparent in columns 0-19 (dots 0-159), diagonal stripes in
         palette 2 beyond: dot (x, y) of a cell has color ((x + y) & 7) + 1; with mosaic
         5 dots across, 4 lines down (§4.11 pp.117-119). Priority 4.

   The program reports PASS once the screen is set up. MIT. */
#include "zoom.h"

int main(void)
{
    u32 x, y, i, k;
    tty_init();
    tty_print("vdp2zoom\n");

    TVMD = 0x0000; /* display off while setting up (p.16) */
    RAMCTL = 0x1000; /* color RAM mode 1: 2048 RGB555 colors */
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;
    VRAM16(0x7FFFE) = RGB(0, 0, 0);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;

    /* characters (20h each) from 100h at 2000h: 100h-107h solid code k + 1; 110h-117h the
       diagonal stripes, row r, dot d = ((d + r) & 7) + 1 (all eight are the same); 10Fh empty */
    for (k = 0; k < 8; k++)
        for (i = 0; i < 32; i++)
            VRAM8(0x2000 + 0x20 * k + i) = (u8)((k + 1) * 0x11);
    for (i = 0; i < 32; i++)
        VRAM8(0x2000 + 0x20 * 15 + i) = 0;
    for (k = 0; k < 8; k++)
        for (y = 0; y < 8; y++)
            for (x = 0; x < 8; x += 2)
                VRAM8(0x2200 + 0x20 * k + y * 4 + x / 2) = (u8)(((x + y) & 7) + 1) << 4 | (u8)(((x + 1 + y) & 7) + 1);

    /* NBG0's page 0 at 4000h (map value 2) and page 1 at 6000h (map value 3), 1-word names */
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++) {
            VRAM16(0x4000 + (y * 64 + x) * 2) = (u16)(0x0100 + (x & 7));
            VRAM16(0x6000 + (y * 64 + x) * 2) = (u16)(0x1000 | (0x0100 + (x & 7)));
        }
    /* NBG1's page at 8000h (map value 4): empty cells, then the stripes from column 20 */
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16(0x8000 + (y * 64 + x) * 2) = (u16)(x < 20 ? 0x010F : 0x2000 | 0x0110);
    for (k = 1; k <= 8; k++) {
        CRAM16(0x00 + k) = RGB(4 * k - 1, 0, 0);
        CRAM16(0x10 + k) = RGB(0, 4 * k - 1, 0);
        CRAM16(0x20 + k) = RGB(31, 31, 4 * k - 1);
    }

    CHCTLA = 0x0000; /* NBG0 and NBG1 16 colors 1x1 */
    CHCTLB = 0x0000; /* NBG2 and NBG3 16 colors 1x1 */
    PNCN(0) = 0x8000;
    PNCN(1) = 0x8000;
    PNCN(2) = 0x8000;
    PLSZ = 0x0000;
    MPOFN = 0x0000;
    MPABN(0) = 0x0202;
    MPCDN(0) = 0x0202;
    MPABN(1) = 0x0404;
    MPCDN(1) = 0x0404;
    MPABN(2) = 0x0303; /* NBG2's planes: NBG0's lower rows with quarter-reduction */
    MPCDN(2) = 0x0303;
    CRAOFA = 0x0000;

    SCXIN0 = 0;
    SCYIN0 = 912;
    ZMXIN0 = 4; /* every fourth dot across */
    ZMYIN0 = 1;
    SCXIN1 = 0;
    SCYIN1 = 0;
    ZMXIN1 = 1;
    ZMYIN1 = 1;
    ZMCTL = 0x0002; /* NBG0 reducible to 1/4 */
    MZCTL = 0x3402; /* 5 dots across, 4 lines down; NBG1 */

    PRINA = 0x0402; /* NBG0 2, NBG1 4 */
    PRINB = 0x0003; /* NBG2 3 */
    BGON = 0x0007;
    TVMD = 0x8000; /* display on, 320 x 224, non-interlace */

    tty_print("PASS\n");
    tty_done(1);
    for (;;)
        tty_beat();
    return 0;
}
