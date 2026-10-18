/* vdp2test (M2): a VDP2 test screen, set up from the VDP2 User's Manual (ST-058) alone.
   peach-test/tests/vdp2.rs checks pixels of the picture against this setup:

   back screen  dark blue, one color (VRAM 7FFFEh)
   NBG0  16 colors, 1x1 cells, 1-word names (mode 0); a checkerboard of a solid red character
         and a transparent one; priority 3
   NBG1  256 colors, 1x1 cells, 2-word names; a band of a horizontal gradient (color RAM
         110h + dot) on cell rows 4-11; priority 4
   NBG2  16 colors, 2x2 characters, 1-word names; one character at character (10, 5) whose
         four cells are codes 2, 3, 4, 5 of palette 2; priority 5
   NBG3  16 colors, 1x1 cells, scrolled by (4, 4); solid green on cell rows 20-27; priority 2

   The program reports PASS once the screen is set up. MIT. */
#include "vdp2.h"

static void fill_page(u32 at, u32 bytes, u32 value, int two_word)
{
    u32 i;
    for (i = 0; i < bytes; i += two_word ? 4 : 2) {
        if (two_word)
            VRAM32(at + i) = value;
        else
            VRAM16(at + i) = (u16)value;
    }
}

int main(void)
{
    u32 x, y, i;
    tty_init();
    tty_print("vdp2test\n");

    TVMD = 0x0000; /* display off while setting up (p.16) */
    RAMCTL = 0x1000; /* color RAM mode 1: 2048 RGB555 colors */
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;

    /* back screen: one color at 7FFFEh (BKTA = 3FFFFh, p.176) */
    VRAM16(0x7FFFE) = RGB(0, 0, 8);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;

    /* characters (20h each): 100h solid code 1, 101h empty, 102h solid code 1 (NBG3) */
    for (i = 0; i < 32; i++) {
        VRAM8(0x2000 + i) = 0x11;
        VRAM8(0x2020 + i) = 0x00;
        VRAM8(0x2040 + i) = 0x11;
    }
    /* NBG1's 256-color character 200h at 4000h (64 bytes, so the next is 202h at 4040h): dot
       (dx, dy) = 10h + dx; 202h empty */
    for (y = 0; y < 8; y++)
        for (x = 0; x < 8; x++) {
            VRAM8(0x4000 + y * 8 + x) = (u8)(0x10 + x);
            VRAM8(0x4040 + y * 8 + x) = 0;
        }
    /* NBG2's 2x2 16-color character 300h at 6000h: cells of codes 2, 3, 4, 5; 304h empty */
    for (i = 0; i < 4; i++) {
        u32 c;
        for (c = 0; c < 32; c++) {
            VRAM8(0x6000 + i * 32 + c) = (u8)((2 + i) * 0x11);
            VRAM8(0x6080 + i * 32 + c) = 0;
        }
    }

    /* NBG0: page at 0 (1-word 1x1: 2000h a page, map value 0) */
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16((y * 64 + x) * 2) = (x + y) & 1 ? 0x0101 : 0x0100;
    PNCN(0) = 0x8000;
    MPABN(0) = 0x0000;
    MPCDN(0) = 0x0000;
    CRAM16(0x01) = RGB(31, 0, 0);

    /* NBG1: page at 8000h (2-word 1x1: 4000h a page, map value 2), palette 10h */
    fill_page(0x8000, 0x4000, 0x00100202, 1);
    for (y = 4; y < 12; y++)
        for (x = 0; x < 64; x++)
            VRAM32(0x8000 + (y * 64 + x) * 4) = 0x00100200;
    PNCN(1) = 0x0000;
    MPABN(1) = 0x0202;
    MPCDN(1) = 0x0202;
    for (i = 0; i < 8; i++)
        CRAM16(0x110 + i) = RGB(0, (u16)(4 * i + 3), (u16)(31 - 4 * i));

    /* NBG2: page at 10000h (1-word 2x2: 800h a page, map value 20h); names hold character
       bits 11-2 (300h -> C0h, 304h -> C1h), palette 2 in bits 15-12 */
    fill_page(0x10000, 0x800, 0x20C1, 0);
    VRAM16(0x10000 + (5 * 32 + 10) * 2) = 0x20C0;
    PNCN(2) = 0x8000;
    MPABN(2) = 0x2020;
    MPCDN(2) = 0x2020;
    CRAM16(0x22) = RGB(31, 31, 0);
    CRAM16(0x23) = RGB(0, 31, 31);
    CRAM16(0x24) = RGB(31, 0, 31);
    CRAM16(0x25) = RGB(31, 31, 31);

    /* NBG3: page at 18000h (map value 0Ch), green on cell rows 20-27, palette 3 */
    fill_page(0x18000, 0x2000, 0x0101, 0);
    for (y = 20; y < 28; y++)
        for (x = 0; x < 64; x++)
            VRAM16(0x18000 + (y * 64 + x) * 2) = 0x3102;
    PNCN(3) = 0x8000;
    MPABN(3) = 0x0C0C;
    MPCDN(3) = 0x0C0C;
    CRAM16(0x31) = RGB(0, 31, 0);
    SCXN3 = 4;
    SCYN3 = 4;

    CHCTLA = 0x1000; /* NBG0 16 colors 1x1, NBG1 256 colors 1x1 */
    CHCTLB = 0x0001; /* NBG2 16 colors 2x2, NBG3 16 colors 1x1 */
    PLSZ = 0x0000;
    MPOFN = 0x0000;
    CRAOFA = 0x0000;
    SCXIN0 = 0;
    SCYIN0 = 0;
    ZMXIN0 = 1; /* the coordinate increments clear to 0 at power-on (p.127) */
    ZMYIN0 = 1;
    ZMXIN1 = 1;
    ZMYIN1 = 1;
    PRINA = 0x0403;
    PRINB = 0x0205;
    BGON = 0x000F;
    TVMD = 0x8000; /* display on, 320 x 224, non-interlace */

    tty_print("PASS\n");
    tty_done(1);
    for (;;)
        tty_beat();
    return 0;
}
