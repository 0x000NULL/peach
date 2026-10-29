/* vdp1fb (2026-10-29, Virtua Fighter Remix's player select): VDP1's frame buffer change modes
   field by field (VDP1 User's Manual ST-013 pp.38-41). One red RGB polygon, 40 x 40, in one of
   three slots, (40,80), (140,80) and (240,80); each new drawing moves it to the next slot. VDP2
   shows only the sprites (type 0, SPCLMD = 1, priority 5) over a dark blue back screen; the
   erase color is 0000h, no sprite (p.22). PTMR = 10b: a drawing starts at each frame change.

   phase 1  1-cycle mode (FCM FCT = 0 0) for 24 fields: a new drawing every field
   phase 2  erase & change (VBE = 1, FCM FCT = 1 1, written after V-blank IN, p.40) for 24
            fields: a new drawing every field
   phase 3  manual mode for 48 fields, as Virtua Fighter Remix writes it: change (1 1) and erase
            (1 0) in turn, after V-blank OUT; a new drawing at each change

   Each field the program writes its phase, its field count and the slot of the list it leaves
   at 060FF800h. peach-test/tests/vdp1.rs checks every field's picture: exactly one polygon, in
   the slot after the last one (nothing missing, nothing left over from an earlier drawing); in
   phase 3 each drawing shows in both fields of its frame (Table 4.3(a), p.41: the buffer is
   "Display and erase/write" in the field after the erase is set, as in 1-cycle mode: the
   reading where p.39 alone is ambiguous). MIT. */
#include "../vdp1test/vdp1.h"
#include "../vdp2test/vdp2.h"

#define SPCTL V2REG(0xE0)
#define CRAOFB V2REG(0xE6)
#define PRISA V2REG(0xF0)
#define RED 0x801Fu
#define REC ((volatile u32 *)0x060FF800u) /* phase, field, slot */

static int failures;
static u32 spin, slot, field;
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

static void vblank_in(void)
{
    while ((VDP2_TVSTAT & 8) && ++spin < 40000000)
        ;
    while (!(VDP2_TVSTAT & 8) && ++spin < 40000000)
        ;
}

static void vblank_out(void)
{
    while ((VDP2_TVSTAT & 8) && ++spin < 40000000)
        ;
}

/* the polygon's command (after the clip and local coordinates) to slot s */
static void place(u32 s)
{
    volatile struct vdp1_cmd *c = VDP1_CMD(2);
    s16 x0 = 40 + 100 * s, y0 = 80;
    c->xa = x0;
    c->ya = y0;
    c->xb = x0 + 39;
    c->yb = y0;
    c->xc = x0 + 39;
    c->yc = y0 + 39;
    c->xd = x0;
    c->yd = y0 + 39;
}

/* a new drawing for the next change: once the current one has ended (EDSR CEF, p.52) */
static void next_drawing(void)
{
    while (!(VDP1_EDSR & 2) && ++spin < 40000000)
        ;
    slot = (slot + 1) % 3;
    place(slot);
}

static void record(u32 phase)
{
    REC[0] = phase;
    REC[1] = field++;
    REC[2] = slot;
}

int main(void)
{
    u32 i;
    volatile struct vdp1_cmd *c;
    tty_init();
    tty_print("vdp1fb\n");

    /* VDP2: sprites only over a dark blue back screen */
    TVMD = 0x0000;
    RAMCTL = 0x1000;
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;
    VRAM16(0x7FFFE) = RGB(0, 0, 8);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;
    CRAOFB = 0x0000;
    SPCTL = 0x0020; /* type 0, SPCLMD = 1 */
    PRISA = 0x0005;
    BGON = 0x0000;

    /* VDP1: system clip, local coordinates, the polygon, the end */
    n = 0;
    sys_clip_and_local();
    c = VDP1_CMD(n++);
    c->ctrl = CMD_POLYGON;
    c->link = 0;
    c->pmod = PMOD_NONTEXTURED;
    c->colr = RED;
    c->srca = 0;
    c->size = 0;
    c->grda = 0;
    VDP1_CMD(n)->ctrl = CMD_END;
    slot = 0;
    place(slot);
    VDP1_TVMR = 0;
    VDP1_FBCR = 0;
    VDP1_EWDR = 0;
    VDP1_EWLR = 0;
    VDP1_EWRR = (320 / 8) << 9 | 223;
    VDP1_PTMR = 2;
    TVMD = 0x8000;

    /* phase 1: 1-cycle mode */
    for (i = 0; i < 24; i++) {
        vblank_in();
        vblank_out();
        VDP1_FBCR = 0;
        next_drawing();
        record(1);
    }
    /* phase 2: erase & change, set right after V-blank IN */
    for (i = 0; i < 24; i++) {
        vblank_in();
        VDP1_TVMR = 8;
        VDP1_FBCR = 3;
        vblank_out();
        next_drawing();
        record(2);
    }
    /* phase 3: VBE back to 0 after V-blank OUT (p.40 step 7), then change and erase in turn */
    for (i = 0; i < 48; i++) {
        vblank_in();
        vblank_out();
        VDP1_TVMR = 0;
        if (i % 2 == 0) {
            VDP1_FBCR = 3;
            next_drawing();
        } else {
            VDP1_FBCR = 2;
        }
        record(3);
    }
    check("in time", spin < 40000000, 1);
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
