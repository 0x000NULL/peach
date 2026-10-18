/* scutest (M1/M2): the SCU's interrupts, timers and DMA against the screen timing, from the SCU
   User's Manual (ST-097) and its Precautions (ST-210), the VDP2 manual's TVSTAT and counters
   (ST-058 p21-24). Expected lines follow ST-210 No.30 (Timer 0 = 1 is the H-blank-in just
   before the first visible line). MIT. */
#include "saturn.h"

void irq_0(void), irq_1(void), irq_2(void), irq_3(void), irq_4(void), irq_5(void), irq_6(void);
void irq_7(void), irq_8(void), irq_9(void), irq_10(void), irq_11(void), irq_12(void), irq_13(void);
u32 get_sr(void);
void set_sr(u32);
u32 get_vbr(void);

static void (*const stubs[14])(void) = {irq_0, irq_1, irq_2, irq_3, irq_4,  irq_5,  irq_6,
                                        irq_7, irq_8, irq_9, irq_10, irq_11, irq_12, irq_13};

volatile u32 irqs[14];
volatile u32 vbi_vcnt, t0_vcnt, vbi_ist;
static int failures;

static u32 latch_vcnt(void)
{
    (void)VDP2_EXTEN; /* EXLTEN = 0: reading EXTEN latches the counters (p19) */
    return VDP2_VCNT;
}

void irq_c(u32 n)
{
    irqs[n]++;
    if (n == 0) {
        vbi_vcnt = latch_vcnt();
        vbi_ist = SCU_IST;
    }
    if (n == 3)
        t0_vcnt = latch_vcnt();
}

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

/* Waits until irqs[n] has grown by `count` since `since` (read before starting what raises
   it: a DMA-illegal interrupt arrives at once); gives up after a long time. */
static void wait_irq(u32 n, u32 since, u32 count)
{
    u32 spin = 0;
    while (irqs[n] - since < count && ++spin < 20000000)
        ;
}

static void unmask(u32 bits)
{
    SCU_IMS = 0xBFFF & ~bits;
}

#define PHYS(p) ((u32)(p) & 0x07FFFFFFu)
#define T32(p) ((volatile u32 *)THROUGH(p))

static u32 src[64] __attribute__((aligned(16)));
static u32 dst[64] __attribute__((aligned(16)));
static u32 dst2[32] __attribute__((aligned(16)));
static u32 dst3[16] __attribute__((aligned(16)));
static u32 dst4[8] __attribute__((aligned(16)));
static u32 table[16] __attribute__((aligned(64)));

static void dma_go(u32 l, u32 r, u32 w, u32 c, u32 ad, u32 md)
{
    SCU_DR(l) = r;
    SCU_DW(l) = w;
    SCU_DC(l) = c;
    SCU_DAD(l) = ad;
    SCU_DMD(l) = md;
    SCU_DEN(l) = 0x101;
}

static void screen(void)
{
    u32 spin = 0, seen_on = 0, seen_off = 0;
    while (++spin < 2000000 && !(seen_on && seen_off)) {
        if (VDP2_TVSTAT & 8)
            seen_on = 1;
        else if (seen_on)
            seen_off = 1;
    }
    check("tvstat vblank toggles", seen_on && seen_off, 1);
    check("tvstat odd", VDP2_TVSTAT & 2, 2);
}

static void blanking(void)
{
    u32 h0, v0;
    unmask(1 << 0 | 1 << 1 | 1 << 2);
    wait_irq(0, irqs[0], 1);
    h0 = irqs[2];
    v0 = irqs[1];
    wait_irq(0, irqs[0], 1);
    check("h-blank-ins a field", irqs[2] - h0, 263);
    check("v-blank-outs a field", irqs[1] - v0, 1);
    check("v-blank-in at line 224", vbi_vcnt, 224 << 1);
    check("taking v-blank-in cleared its status", vbi_ist & 1, 0);
}

static void timers(void)
{
    u32 n;
    unmask(1 << 0 | 1 << 3);
    SCU_T0C = 100;
    SCU_T1MD = 0x001;
    wait_irq(0, irqs[0], 1);
    n = irqs[3];
    wait_irq(0, irqs[0], 1);
    check("timer 0 once a field", irqs[3] - n, 1);
    check("timer 0 line", t0_vcnt, (100 - 2) << 1);
    unmask(1 << 0 | 1 << 4);
    SCU_T1S = 0x50;
    SCU_T1MD = 0x101; /* on the Timer 0 line only */
    wait_irq(0, irqs[0], 1);
    n = irqs[4];
    wait_irq(0, irqs[0], 1);
    check("timer 1 on the timer 0 line", irqs[4] - n, 1);
    SCU_T1MD = 0x001; /* every line */
    wait_irq(0, irqs[0], 1);
    n = irqs[4];
    wait_irq(0, irqs[0], 1);
    check("timer 1 every line", irqs[4] - n, 263);
    SCU_T1S = 0x1B0; /* past the line's 1AAh counts: never (ST-210 No.31) */
    wait_irq(0, irqs[0], 1);
    n = irqs[4];
    wait_irq(0, irqs[0], 1);
    check("timer 1 too long", irqs[4] - n, 0);
    SCU_T1MD = 0;
}

static void dma(void)
{
    u32 i, ok, n;
    volatile u16 *v;
    for (i = 0; i < 64; i++) {
        T32(&src[i])[0] = 0x11111111u * (i & 15) + i;
        T32(&dst[i])[0] = 0;
    }
    /* level 0, GO, work RAM-H to work RAM-H, with its end interrupt */
    unmask(1 << 9 | 1 << 10 | 1 << 11 | 1 << 12);
    n = irqs[11];
    dma_go(0, PHYS(src), PHYS(dst), 256, 0x101, 7);
    wait_irq(11, n, 1);
    check("level 0 end", irqs[11] - n, 1);
    for (ok = 1, i = 0; i < 64; i++)
        ok &= T32(&dst[i])[0] == T32(&src[i])[0];
    check("level 0 copy", ok, 1);

    /* level 1 to VDP2 VRAM over the B-bus, 16 bits at a time (write add 2) */
    n = irqs[10];
    dma_go(1, PHYS(src), PHYS(VDP2_VRAM), 64, 0x101, 7);
    wait_irq(10, n, 1);
    v = (volatile u16 *)VDP2_VRAM;
    for (ok = 1, i = 0; i < 32; i++)
        ok &= v[i] == ((volatile u16 *)THROUGH(src))[i];
    check("b-bus copy", ok, 1);

    /* the manual's add-value example (p25): 16-bit words 32 bytes apart in VDP1 VRAM */
    n = irqs[11];
    dma_go(0, PHYS(src), PHYS(VDP1_VRAM) + 8, 0x40, 0x105, 7);
    wait_irq(11, n, 1);
    v = (volatile u16 *)(VDP1_VRAM + 8);
    for (ok = 1, i = 0; i < 32; i++)
        ok &= v[16 * i] == ((volatile u16 *)THROUGH(src))[i] && v[16 * i + 1] == 0;
    check("write add 32", ok, 1);

    /* indirect (ST-210 No.25): count, write address, read address; the last read has bit 31 */
    T32(&table[0])[0] = 16;
    T32(&table[1])[0] = PHYS(dst2);
    T32(&table[2])[0] = PHYS(src);
    T32(&table[3])[0] = 16;
    T32(&table[4])[0] = PHYS(dst2) + 16;
    T32(&table[5])[0] = PHYS(src) + 32;
    T32(&table[6])[0] = 8;
    T32(&table[7])[0] = PHYS(dst2) + 64;
    T32(&table[8])[0] = (PHYS(src) + 64) | 0x80000000u;
    n = irqs[11];
    SCU_DW(0) = PHYS(table);
    SCU_DAD(0) = 0x101;
    SCU_DMD(0) = 0x01000007;
    SCU_DEN(0) = 0x101;
    wait_irq(11, n, 1);
    ok = 1;
    for (i = 0; i < 4; i++)
        ok &= T32(&dst2[i])[0] == T32(&src[i])[0] && T32(&dst2[4 + i])[0] == T32(&src[8 + i])[0];
    ok &= T32(&dst2[16])[0] == T32(&src[16])[0] && T32(&dst2[17])[0] == T32(&src[17])[0];
    check("indirect", ok, 1);

    /* read and write update: two starts copy consecutive blocks */
    n = irqs[9];
    dma_go(2, PHYS(src), PHYS(dst3), 16, 0x101, 0x00010107);
    wait_irq(9, n, 1);
    n = irqs[9];
    SCU_DEN(2) = 0x101;
    wait_irq(9, n, 1);
    for (ok = 1, i = 0; i < 8; i++)
        ok &= T32(&dst3[i])[0] == T32(&src[i])[0];
    check("update copies", ok, 1);
    check("read update", SCU_DR(2), PHYS(src) + 32);
    check("write update", SCU_DW(2), PHYS(dst3) + 32);

    /* writing the A-bus is illegal (ST-210 No.01) */
    n = irqs[12];
    i = irqs[11];
    dma_go(0, PHYS(src), 0x02000000u, 16, 0x101, 7);
    wait_irq(12, n, 1);
    check("illegal", irqs[12] - n, 1);
    check("illegal: no end", irqs[11] - i, 0);

    /* started by V-blank-in (factor 000b) */
    for (i = 0; i < 8; i++)
        T32(&dst4[i])[0] = 0;
    unmask(1 << 0 | 1 << 9);
    SCU_DR(2) = PHYS(src);
    SCU_DW(2) = PHYS(dst4);
    SCU_DC(2) = 32;
    SCU_DAD(2) = 0x101;
    SCU_DMD(2) = 0;
    n = irqs[9];
    SCU_DEN(2) = 0x100;
    wait_irq(9, n, 1);
    SCU_DEN(2) = 0;
    for (ok = 1, i = 0; i < 8; i++)
        ok &= T32(&dst4[i])[0] == T32(&src[i])[0];
    check("v-blank-in start", ok, 1);
    (void)n;
}

static void smpc_irq(void)
{
    u32 n = irqs[7];
    unmask(1 << 7);
    SMPC_IREG(0) = 1;
    SMPC_IREG(1) = 0;
    SMPC_IREG(2) = 0xF0;
    smpc_command(SMPC_INTBACK);
    wait_irq(7, n, 1);
    check("smpc interrupt", irqs[7] - n, 1);
}

int main(void)
{
    u32 *vbr = (u32 *)get_vbr(), i;
    tty_init();
    tty_print("scutest\n");
    for (i = 0; i < 14; i++)
        vbr[0x40 + i] = (u32)stubs[i];
    SCU_IMS = 0xBFFF;
    set_sr(get_sr() & ~0xF0u);
    screen();
    blanking();
    timers();
    dma();
    smpc_irq();
    SCU_IMS = 0xBFFF;
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
