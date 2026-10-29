/* paltest (M8 item 6): a PAL machine, run from a disc whose IP.BIN area symbols are "E" only.
   From the documents: TVSTAT's PAL flag (VDP2 User's Manual ST-058 p.23), the 256-line mode,
   PAL only (p.17), the SMPC's Europe PAL area code Ch and the PAL clocks, 26.6875 MHz and
   28.4375 MHz after CKCHG352 (SMPC User's Manual ST-169). From the choices
   (2026-10-28): 313 lines a field (ST-169's PAL clock / (1708 x 312.5) is exactly 50.00 Hz),
   1708 and 1820 clocks a line as in NTSC, V-blank-in at the last visible line. The clock is
   measured against the SMPC's RTC: fields per 5 seconds, 26687500 / (1708 x 313) x 5 = 249.6
   (NTSC's would be 299). MIT. */
#include "saturn.h"

void irq_0(void), irq_1(void), irq_2(void);
u32 get_sr(void);
void set_sr(u32);
u32 get_vbr(void);

volatile u32 irqs[3];
volatile u32 vbi_vcnt;
static int failures;

static u32 latch_vcnt(void)
{
    (void)VDP2_EXTEN; /* EXLTEN = 0: reading EXTEN latches the counters (ST-058 p19) */
    return VDP2_VCNT;
}

void irq_c(u32 n)
{
    irqs[n]++;
    if (n == 0)
        vbi_vcnt = latch_vcnt();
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

static void check_range(const char *what, u32 got, u32 lo, u32 hi)
{
    if (got >= lo && got <= hi)
        return;
    failures++;
    tty_print("FAIL ");
    tty_print(what);
    tty_print(" got ");
    tty_hex(got);
    tty_print(" want ");
    tty_hex(lo);
    tty_print("-");
    tty_hex(hi);
    tty_print("\n");
}

static void wait_fields(u32 count)
{
    u32 since = irqs[0], spin = 0;
    while (irqs[0] - since < count && ++spin < 50000000)
        ;
}

/* INTBACK's status block alone (IREG1 = 0: no peripheral data, ST-169) and its OREG n. */
static u32 status_oreg(u32 n)
{
    while (SMPC_SF & 1)
        ;
    SMPC_SF = 1;
    SMPC_IREG(0) = 0x01;
    SMPC_IREG(1) = 0x00;
    SMPC_IREG(2) = 0xF0;
    SMPC_COMREG = SMPC_INTBACK;
    while (SMPC_SF & 1)
        ;
    return SMPC_OREG(n);
}

/* The RTC's seconds (OREG7, BCD) once a field until they change: the field count at the edge. */
static u32 next_second(void)
{
    u32 s = status_oreg(7), spin = 0;
    while (++spin < 200) {
        wait_fields(1);
        if (status_oreg(7) != s)
            break;
    }
    return irqs[0];
}

static void blanking(u32 lines)
{
    u32 h0;
    wait_fields(1);
    h0 = irqs[2];
    wait_fields(1);
    check("h-blank-ins a field", irqs[2] - h0, 313);
    check("v-blank-in line", vbi_vcnt, lines << 1);
}

static void clock(const char *what)
{
    u32 start = next_second(), i;
    for (i = 0; i < 4; i++)
        next_second();
    check_range(what, next_second() - start, 249, 250);
}

int main(void)
{
    u32 *vbr = (u32 *)get_vbr();
    tty_init();
    tty_print("paltest\n");
    vbr[0x40] = (u32)irq_0;
    vbr[0x41] = (u32)irq_1;
    vbr[0x42] = (u32)irq_2;
    SCU_IMS = 0xBFFF & ~(1u << 0 | 1u << 1 | 1u << 2);
    set_sr(get_sr() & ~0xF0u);

    check("tvstat pal", VDP2_TVSTAT & 1, 1);
    check("area", status_oreg(9), 0x0C);

    VDP2_TVMD = 0x8000; /* display on, 320 x 224 */
    blanking(224);
    VDP2_TVMD = 0x8020; /* VRESO 10b: 256 lines, PAL only (ST-058 p.17) */
    wait_fields(1);
    blanking(256);
    clock("fields in 5 seconds (320)");

    smpc_command(0x0E); /* CKCHG352: 28.4375 MHz on PAL (ST-169) */
    VDP2_TVMD = 0x8021;
    wait_fields(2);
    blanking(256);
    clock("fields in 5 seconds (352)");

    SCU_IMS = 0xBFFF;
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
