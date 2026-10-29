/* vcrtest (M8, exceptions group Z): the boot's end state for the on-chip vector numbers, on both
   CPUs, and an interrupt taken through each (docs/HLE-BIOS.md, "the on-chip vectors"):
   - VCRC = 6465h: the FRT input capture at 64h (ST-202) and the output compare at 65h (observed
     from titles: five titles, one on its slave,
     install their handler at 65h and never write VCRC);
   - VCRWDT = 6800h: the WDT interval timer at 68h (observed from titles' vector use
     on the master; the slave's a choice, 2026-10-28), BCMV 0;
   - VCRD, VCRDIV, VCRDMA0/1: 0, the manual's reset values.
   Then the master takes an FRT compare-match A interrupt and a WDT interval interrupt with only
   their level and enable bits written, as those titles do. MIT. */
#include "saturn.h"

#define SHARED ((volatile u32 *)THROUGH(0x06090000))
/* SHARED[0] slave done, [1] VCRC, [2] VCRWDT, [3] VCRD, [4] VCRDIV, [5] VCRDMA0, [6] VCRDMA1 */

#define VCRC REG16(0xFFFFFE66u)
#define VCRD REG16(0xFFFFFE68u)
#define IPRB REG16(0xFFFFFE60u)
#define IPRA REG16(0xFFFFFEE2u)
#define VCRWDT REG16(0xFFFFFEE4u)
#define VCRDIV REG32(0xFFFFFF0Cu)
#define VCRDMA0 REG32(0xFFFFFFA0u)
#define VCRDMA1 REG32(0xFFFFFFA8u)
#define FRT_OCRH REG8(0xFFFFFE14u)
#define FRT_OCRL REG8(0xFFFFFE15u)
#define FRT_TOCR REG8(0xFFFFFE17u)
#define WDT_W REG16(0xFFFFFE80u)

void oci_entry(void), wdt_entry(void);
u32 get_sr(void), get_vbr(void);
void set_sr(u32);

volatile u32 oci_count, wdt_count;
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

static void read_vcrs(volatile u32 *out)
{
    out[1] = VCRC;
    out[2] = VCRWDT;
    out[3] = VCRD;
    out[4] = VCRDIV;
    out[5] = VCRDMA0;
    out[6] = VCRDMA1;
}

static void check_vcrs(const char *who, volatile u32 *v)
{
    tty_print(who);
    tty_print("\n");
    check("VCRC", v[1], 0x6465);
    check("VCRWDT", v[2], 0x6800);
    check("VCRD", v[3], 0);
    check("VCRDIV", v[4], 0);
    check("VCRDMA0", v[5], 0);
    check("VCRDMA1", v[6], 0);
}

void slave_main(void)
{
    FRT_TIER = 0x01;
    read_vcrs(SHARED);
    SHARED[0] = 1;
    SINIT = 0; /* signal the master */
    for (;;)
        __asm__ volatile("sleep");
}

/* 1 once *count has grown by 3; 0 after a long time. */
static u32 wait3(volatile u32 *count)
{
    u32 since = *count, spin = 0;
    while (*count - since < 3 && ++spin < 20000000)
        ;
    return *count - since >= 3;
}

int main(void)
{
    u32 *vbr = (u32 *)get_vbr(), i, n;
    u32 mine[7];
    tty_init();
    tty_print("vcrtest\n");

    /* the end state, read before anything is written */
    read_vcrs(mine);
    check_vcrs("master", mine);
    for (i = 0; i < 7; i++)
        SHARED[i] = 0;
    FRT_TIER = 0x01;
    FRT_FTCSR = 0;
    SLAVE_ENTRY = (u32)slave_main;
    smpc_command(SMPC_SSHON);
    for (n = 0; SHARED[0] == 0 && ++n < 2000000;)
        ;
    check("slave ran", SHARED[0], 1);
    check_vcrs("slave", SHARED);

    /* FRT compare match A every 400h counts (CCLRA), level 8 */
    vbr[0x65] = (u32)oci_entry;
    FRT_TOCR = 0x00; /* OCRA selected */
    FRT_OCRH = 0x04;
    FRT_OCRL = 0x00;
    FRT_FTCSR = 0x01; /* CCLRA */
    IPRB = 0x0800;
    FRT_TIER = 0x09; /* OCIAE */
    set_sr(get_sr() & ~0xF0u);
    check("frt compare interrupt at 65h", wait3(&oci_count), 1);
    FRT_TIER = 0x01;
    IPRB = 0;

    /* WDT interval timer, level 8 */
    vbr[0x68] = (u32)wdt_entry;
    IPRA = 0x0080;
    WDT_W = 0x5A00; /* WTCNT = 0 */
    WDT_W = 0xA522; /* TME, interval mode, clock / 128 */
    check("wdt interval interrupt at 68h", wait3(&wdt_count), 1);
    WDT_W = 0xA518; /* stopped */
    IPRA = 0;

    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
