/* vdp2ilace (M2): double-density interlace (VDP2 User's Manual ST-058 §2.2 p14, p17), a 320 x
   448 picture whose odd and even fields show different lines. peach-test/tests/vdp2.rs checks
   every dot of the woven frame against this setup:

   TVMD   80C0h: display on, double-density interlace, 320 dots, 224 lines a field
   back   one color a line from the table at 70000h (BKCLMD, §7.2 p175), 448 entries, the odd and
          even fields' lines stored together: picture line L is RGB(L >> 4, 0, 8) when L is odd,
          RGB(0, L >> 4, 8) when it is even
   NBG0   16 colors, 1x1 cells, 1-word names: solid red cells on the frame of cells 0-39 x 0-55
          (the whole 320 x 448) and on the diagonal, cell (y * 39 / 55, y) for y 0-55
   W0     dots 160-319, field lines 50-99 (bits 8-1 of the position registers, Table 8.2 p183):
          NBG0's transparency window, inside

   The program checks that TVSTAT's ODD alternates field by field (p23) and that VCNT's VCT0 is
   the field, 0 odd and 1 even (Table 2.4 p24), then reports PASS. MIT. */
#include "../vdp2fx/fx.h"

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

static u32 spin;

/* to the start of the next V-blank (TVSTAT VBLANK, bit 3) */
static void vblank_in(void)
{
    while ((VDP2_TVSTAT & 8) && ++spin < 40000000)
        ;
    while (!(VDP2_TVSTAT & 8) && ++spin < 40000000)
        ;
}

/* into the next field's first line: V-blank ends a line before the field does (at the old
   field's last line), so one H-blank further on */
static void field_start(void)
{
    vblank_in();
    while ((VDP2_TVSTAT & 8) && ++spin < 40000000)
        ;
    while (!(VDP2_TVSTAT & 4) && ++spin < 40000000)
        ;
    while ((VDP2_TVSTAT & 4) && ++spin < 40000000)
        ;
}

int main(void)
{
    u32 x, y, i, odd, changes = 0, vct0 = 0;
    tty_init();
    tty_print("vdp2ilace\n");

    TVMD = 0x0000; /* display off while setting up (p.16) */
    RAMCTL = 0x1000; /* color RAM mode 1: 2048 RGB555 colors */
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;

    /* the back screen's line table: 448 lines at 70000h (BKTA = 38000h, BKCLMD on) */
    for (i = 0; i < 448; i++)
        VRAM16(0x70000 + 2 * i) = i & 1 ? RGB(i >> 4, 0, 8) : RGB(0, i >> 4, 8);
    BKTAU = 0x8003;
    BKTAL = 0x8000;

    /* characters (20h each): 100h solid code 1, 101h empty */
    for (i = 0; i < 32; i++) {
        VRAM8(0x2000 + i) = 0x11;
        VRAM8(0x2020 + i) = 0x00;
    }
    /* NBG0: page at 0 (1-word 1x1: 2000h a page, map value 0), 64 x 64 cells */
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++) {
            int on = y < 56 && x < 40 && (x == 0 || x == 39 || y == 0 || y == 55 || x == y * 39 / 55);
            VRAM16((y * 64 + x) * 2) = on ? 0x0100 : 0x0101;
        }
    PNCN(0) = 0x8000;
    MPABN(0) = 0x0000;
    MPCDN(0) = 0x0000;
    CRAM16(0x01) = RGB(31, 0, 0);

    /* W0: dots 160-319 (normal-mode units, dots * 2, Table 8.1), field lines 50-99 */
    WPSX(0) = 160 * 2;
    WPSY(0) = 50 << 1;
    WPEX(0) = 319 * 2;
    WPEY(0) = 99 << 1;
    WCTLA = 0x0002; /* NBG0: W0 enabled, inside */

    CHCTLA = 0x0000; /* NBG0 16 colors 1x1 */
    PLSZ = 0x0000;
    MPOFN = 0x0000;
    CRAOFA = 0x0000;
    SCXIN0 = 0;
    SCYIN0 = 0;
    ZMXIN0 = 1; /* the coordinate increments clear to 0 at power-on (p.127) */
    ZMYIN0 = 1;
    PRINA = 0x0003;
    BGON = 0x0001;
    TVMD = 0x80C0; /* display on, double-density interlace, 320 x 224 a field */

    /* ODD alternates field by field, and VCT0 is the field */
    field_start();
    odd = VDP2_TVSTAT & 2;
    for (i = 0; i < 8; i++) {
        u32 now, v;
        field_start();
        now = VDP2_TVSTAT & 2;
        (void)VDP2_EXTEN; /* EXLTEN = 0: reading EXTEN latches the counters (p19) */
        v = VDP2_VCNT;
        if (now != odd)
            changes++;
        if ((v & 1) == (now ? 0u : 1u))
            vct0++;
        odd = now;
    }
    check("odd alternations", changes, 8);
    check("vct0 is the field", vct0, 8);
    check("in time", spin < 40000000, 1);
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
