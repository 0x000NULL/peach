/* vdp2fx: VDP2 windows and color calculation, set up from the VDP2 User's Manual (ST-058)
   alone. peach-test/tests/vdp2.rs checks pixels of the picture against this setup:

   back screen  dark blue, one color (VRAM 7FFFEh)
   NBG1  16 colors, 1x1 cells; solid green everywhere; priority 2
   NBG0  16 colors, 1x1 cells; vdp2test's checkerboard of solid red and transparent cells;
         priority 3; color calculation on at ratio 15 (red and green half each, §12)
   W0    dots 80-239, lines 56-167: NBG0's transparency window (inside), so only green shows
   W1    dots 240-319, every line: the color calculation window (inside), so red stays red

   The program reports PASS once the screen is set up. MIT. */
#include "fx.h"

int main(void)
{
    u32 x, y, i;
    tty_init();
    tty_print("vdp2fx\n");

    TVMD = 0x0000; /* display off while setting up (p.16) */
    RAMCTL = 0x1000; /* color RAM mode 1: 2048 RGB555 colors */
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;

    VRAM16(0x7FFFE) = RGB(0, 0, 8);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;

    /* characters (20h each): 100h solid code 1, 101h empty, 102h solid code 1 */
    for (i = 0; i < 32; i++) {
        VRAM8(0x2000 + i) = 0x11;
        VRAM8(0x2020 + i) = 0x00;
        VRAM8(0x2040 + i) = 0x11;
    }

    /* NBG0: page at 0 (1-word 1x1: 2000h a page, map value 0), palette 0 */
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16((y * 64 + x) * 2) = (x + y) & 1 ? 0x0101 : 0x0100;
    PNCN(0) = 0x8000;
    MPABN(0) = 0x0000;
    MPCDN(0) = 0x0000;
    CRAM16(0x01) = RGB(31, 0, 0);

    /* NBG1: page at 8000h (map value 4), character 102h of palette 1 everywhere */
    for (i = 0; i < 64 * 64; i++)
        VRAM16(0x8000 + i * 2) = 0x1102;
    PNCN(1) = 0x8000;
    MPABN(1) = 0x0404;
    MPCDN(1) = 0x0404;
    CRAM16(0x11) = RGB(0, 31, 0);

    CHCTLA = 0x0000; /* NBG0 and NBG1 16 colors 1x1 */
    PLSZ = 0x0000;
    MPOFN = 0x0000;
    CRAOFA = 0x0000;
    SCXIN0 = 0;
    SCYIN0 = 0;
    ZMXIN0 = 1; /* the coordinate increments clear to 0 at power-on (p.127) */
    ZMYIN0 = 1;
    ZMXIN1 = 1;
    ZMYIN1 = 1;
    PRINA = 0x0203;

    /* windows: W0 dots 80-239 lines 56-167, W1 dots 240-319 every line */
    WPSX(0) = 80 * 2;
    WPSY(0) = 56;
    WPEX(0) = 239 * 2;
    WPEY(0) = 167;
    WPSX(1) = 240 * 2;
    WPSY(1) = 0;
    WPEX(1) = 319 * 2;
    WPEY(1) = 223;
    WCTLA = 0x0002; /* NBG0: W0 enabled, inside */
    WCTLD = 0x0800; /* color calculation window: W1 enabled, inside */

    /* color calculation: NBG0 enabled, ratio mode, NBG0's ratio 15 (16:16) */
    CCRNA = 0x000F;
    CCCTL = 0x0001;

    BGON = 0x0003;
    TVMD = 0x8000; /* display on, 320 x 224, non-interlace */

    tty_print("PASS\n");
    tty_done(1);
    for (;;)
        tty_beat();
    return 0;
}
